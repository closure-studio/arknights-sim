use arknights_sim::{Battle, Deploy, Operator, Order, Outcome, Replay, Result, Scenario, batch};
use std::{
    error::Error,
    fmt, fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

const USAGE: &str =
    "arknights-sim [replay.json] [--trace | --batch] [--level FILE] [--enemies FILE]";
fn legacy(rows: Vec<[usize; 3]>) -> Replay {
    let mut squad = vec![];
    let mut timeline = vec![];
    for (slot, [frame, row, col]) in rows.into_iter().enumerate() {
        squad.push(Operator {
            id: format!("tower-{slot}"),
            cost: 10,
            attack: 400,
            range: 2.5,
            interval: 30,
            crit_bps: 0,
        });
        timeline.push(Order {
            frame,
            deploy: Deploy { slot, row, col },
        });
    }
    Replay {
        seed: 0,
        squad,
        timeline,
    }
}

#[derive(Debug)]
struct ScenarioLoadError {
    stage_table: PathBuf,
    source: Box<dyn Error + Send + Sync>,
}

impl fmt::Display for ScenarioLoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "loading scenario with {}: {}",
            self.stage_table.display(),
            self.source
        )
    }
}

impl Error for ScenarioLoadError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        Some(self.source.as_ref())
    }
}

fn load_scenario(path: &Path, db: &Path) -> Result<Scenario> {
    let level = fs::read(path)?;
    let enemies = fs::read(db)?;
    let path = fs::canonicalize(path)?;
    let Some(levels) = path.ancestors().skip(1).find(|p| p.ends_with("levels")) else {
        return Scenario::from_json(&level, &enemies);
    };
    let stage_table = levels.with_file_name("excel/stage_table.json");
    match fs::read(&stage_table) {
        Ok(table) => {
            // Stage table IDs are ASCII, so a lossy key can only miss (ordinary settlement).
            let level_id = path.strip_prefix(levels)?.to_string_lossy();
            Scenario::from_stage_json(&level, &enemies, &table, &level_id)
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            return Scenario::from_json(&level, &enemies);
        }
        Err(e) => Err(e.into()),
    }
    .map_err(|source| {
        ScenarioLoadError {
            stage_table,
            source,
        }
        .into()
    })
}

fn main() -> Result<()> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("data/levels");
    let mut level = root.join("obt/main/level_main_00-01.json");
    let mut db = root.join("enemydata/enemy_database.json");
    let (mut trace, mut many, mut file) = (false, false, None);
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--trace") => trace = true,
            Some("--batch") => many = true,
            Some("--level") => level = args.next().ok_or(USAGE)?.into(),
            Some("--enemies") => db = args.next().ok_or(USAGE)?.into(),
            Some("-h" | "--help") => {
                println!("{USAGE}");
                return Ok(());
            }
            _ if file.is_none() && !arg.to_string_lossy().starts_with('-') => file = Some(arg),
            _ => return Err(USAGE.into()),
        }
    }
    if many && (trace || file.is_none()) {
        return Err(USAGE.into());
    }
    let input = match file {
        Some(path) => fs::read(path)?,
        None => b"[]".to_vec(),
    };
    let stage = load_scenario(&level, &db)?;
    let mut out = io::BufWriter::new(io::stdout().lock());
    if many {
        let jobs: Vec<Replay> = serde_json::from_slice(&input)?;
        for (index, result) in batch(&stage, jobs).enumerate() {
            let row = match result {
                Ok(state) => serde_json::json!({"index":index,"state":state}),
                Err(error) => serde_json::json!({"index":index,"error":error.to_string()}),
            };
            writeln!(out, "{row}")?;
        }
    } else {
        let replay = if input.iter().find(|c| !c.is_ascii_whitespace()) == Some(&b'[') {
            legacy(serde_json::from_slice(&input)?)
        } else {
            serde_json::from_slice(&input)?
        };
        let mut battle = Battle::new(&stage, replay)?;
        loop {
            let state = battle.step(&[])?;
            let done = state.result != Outcome::Running;
            if trace || done {
                serde_json::to_writer(&mut out, state)?;
                writeln!(out)?;
            }
            if done {
                break;
            }
        }
    }
    out.flush()?;
    Ok(())
}
