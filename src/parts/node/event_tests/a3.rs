use super::*;
use crate::engine::CancelReason;

#[test]
fn wscoot_adds_miss_without_losing_an_earlier_block_immunity() {
    let mut raw = row("wscoot_sk2[mode]", "SetIgnoreCancelReasonMask");
    let field = "_ignoreCancelReasonMask";
    let miss = checked_node(raw.clone(), field);
    raw[field] = json!("NONE");
    let none = load(json!([raw])).unwrap();
    let (mut b, id, _, mut s) = owner();
    for (list, cancelled) in [(miss, false), (none, true)] {
        s.modifier = Modifier::hp(Fp::from(-1), ObjectPtr::new(&b, id));
        s.modifier.ignore_cancel = 1 << CancelReason::Blocked as u32;
        assert!(b.run_actions(&list, None, BUFF, &mut s));
        assert!(!s.modifier.cancel(CancelReason::Blocked));
        assert_eq!(s.modifier.cancel(CancelReason::Miss), cancelled);
    }
}
