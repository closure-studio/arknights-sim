#!/usr/bin/env bash
# 在当前目录运行一个模型，最终回答写到标准输出：agent.sh <模型> <思考等级> <会话名> < 提示词
# claude-* 用 claude，gemini-* 用 agy（如 gemini-4-neon），codex/* 用 codex（如 codex/gpt-6.3-astra），其余用 pi（如 sub2api-openai/gpt-6.3-astra）。同一目录、同一会话名再次运行就是续接。
set -euo pipefail
model=$1 effort=$2 name=$3
root=$(cd "$(dirname "$0")/.." && pwd)
dir=$root/.agent-tools/sessions
mkdir -p "$dir"
# claude 和 pi 都关掉自动查找，只附上这一份：worktree 里没有它，自动查找的结果因程序和目录而异
agents=$root/AGENTS.md
[[ -r $agents ]] || { echo "读不到 $agents" >&2; exit 1; }
# 防止一个 worker 编译时耗尽整机内存
run=(systemd-run --quiet --scope --collect -p MemoryMax=3G -p MemorySwapMax=0)

id=$(python3 -c 'import sys, uuid; print(uuid.uuid5(uuid.NAMESPACE_URL, sys.argv[1]))' "$PWD/$name")

if [[ $model == gemini-* ]]; then
  # agy 不能附加系统提示，只会从当前目录查到仓库根；链接已被 .git/info/exclude 忽略
  [[ -e AGENTS.md ]] || ln -sf "$agents" AGENTS.md
  # agy 的会话 ID 由它自己生成，一开始就存下，中途被杀也能续接
  saved=$dir/agy-$id session=()
  [[ -s $saved ]] && session=(--conversation "$(<"$saved")")
  # setpriv：本脚本被杀时 agy 一起退出（另外两个分支用 exec，没有这个问题）
  setpriv --pdeathsig TERM "${run[@]}" agy --no-server --dangerously-skip-permissions --model "$model-$effort" \
    "${session[@]}" --output-format stream-json -p="$(cat)" </dev/null | python3 -c '
import json, sys
step, text = None, ""
for line in sys.stdin:
    event = json.loads(line)
    if event["event"] == "init":
        with open(sys.argv[1], "w") as f:
            f.write(event["conversation_id"])
    update = event.get("step_update", {})
    if update.get("step_type") == "agent_response":
        if update["step_index"] != step:
            step, text = update["step_index"], ""
        text += update.get("text_delta", "")
print(text, end="")  # 只要最后一步的回答，result 里混有过程文字
' "$saved"
  exit
fi

if [[ $model == codex/* ]]; then
  # codex 的会话 ID 也由它自己生成，处理方式同 agy
  saved=$dir/codex-$id session=()
  [[ -s $saved ]] && session=(resume "$(<"$saved")")
  # 保证每个会话至少两轮对话：第一轮只调查，停下来问
  ask='The user is the Commander, who reads each of your messages and answers it. In your first turn only investigate: then stop with your findings, your plan, and the questions or decisions you need, and write no code before the answer. Later, whenever you need a decision, stop and ask instead of guessing.'
  exec python3 -c '
import glob, json, os, subprocess, sys
LIMIT, HANDOFF = 100, 75  # 单会话累计工具调用：上限、交接线；上下文的交接线也是 75%
saved, command = sys.argv[1], sys.argv[2:]
turn, calls, context, text = 1, 0, 0, ""
if os.path.exists(saved):
    for path in glob.glob(os.path.expanduser("~/.codex/sessions/*/*/*/*" + open(saved).read() + ".jsonl")):
        for line in open(path):
            payload = json.loads(line).get("payload") or {}
            turn += payload.get("type") == "task_started"
            calls += payload.get("type") in ("function_call", "custom_tool_call")
            info = payload.get("info") if payload.get("type") == "token_count" else None
            if info and info.get("model_context_window"):
                context = 100 * info["last_token_usage"]["total_tokens"] // info["model_context_window"]
if calls >= HANDOFF or context >= HANDOFF:
    sys.exit(f"codex: handoff, session has used {calls}/{LIMIT} calls and {context}% of its context, start a new session")
codex = subprocess.Popen(command, stdout=subprocess.PIPE, text=True)
for line in codex.stdout:
    event = json.loads(line)
    kind = event.get("item", {}).get("type")
    if event["type"] == "thread.started":
        with open(saved, "w") as f:
            f.write(event["thread_id"])
    elif event["type"] == "item.completed" and kind == "agent_message":
        text = event["item"]["text"]
    elif event["type"] == "item.completed" and kind in ("command_execution", "file_change", "mcp_tool_call", "web_search"):
        calls += 1
        if calls >= LIMIT:
            codex.kill()
            sys.exit(f"codex: turn {turn} stopped at {calls}/{LIMIT} calls, start a new session")
    elif event["type"] in ("error", "turn.failed"):
        print(line, end="", file=sys.stderr)  # go.sh 靠 stderr 判断要不要重试
print(f"codex: turn {turn}, {calls}/{LIMIT} calls", file=sys.stderr)
print(text, end="")
sys.exit(codex.wait())
' "$saved" setpriv --pdeathsig KILL "${run[@]}" codex exec --json --dangerously-bypass-approvals-and-sandbox --skip-git-repo-check -m "${model#codex/}" \
    -c model_reasoning_effort="$effort" -c project_doc_max_bytes=0 \
    -c developer_instructions="$(<"$agents")"$'\n\n'"$ask" "${session[@]}" -
fi

if [[ $model != claude-* ]]; then
  tier=()
  # 全局配置给 astra 开了 fast，且没有关闭参数：先固定为 fast 再切换，结果必为 default
  [[ $model == */gpt-6.3-astra ]] && tier=(/toggle-fast --fast)
  exec "${run[@]}" pi -p "${tier[@]}" --no-mcp -nc --append-system-prompt "$agents" --session-dir "$dir" --session-id "$name" --model "$model" --thinking "$effort" "$(cat)" </dev/null
fi

session=(--session-id "$id")
compgen -G "$HOME/.claude/projects/*/$id.jsonl" >/dev/null && session=(--resume "$id")
tools=Bash,Read,Edit,Write,Glob,Grep
# snapshot off：否则续接的会话沿用旧的系统提示，读不到 AGENTS.md
context=(--settings "{\"claudeMdExcludes\":[\"$(dirname "$root")/AGENTS.md\",\"$agents\"]}"
  --append-system-prompt-file "$agents" --system-prompt-snapshot off)
# root 不能用 --dangerously-skip-permissions，直接放行这些工具，效果相同
BASH_DEFAULT_TIMEOUT_MS=2400000 BASH_MAX_TIMEOUT_MS=2400000 exec "${run[@]}" \
  claude -p --model "$model" --effort "$effort" "${session[@]}" "${context[@]}" --strict-mcp-config \
  --tools "$tools" --allowedTools "$tools" --permission-mode dontAsk
