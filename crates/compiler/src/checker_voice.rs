//! Voice-leading checks over observable cell onsets.

use super::CheckReport;
use crate::bundle::CellSnapshot;

pub(super) fn onsets(c: &CellSnapshot) -> Vec<(u32, u8)> {
    let mut v: Vec<(u32, u8)> = c
        .right
        .iter()
        .enumerate()
        .map(|(i, p)| (i as u32, *p))
        .collect();
    v.extend(c.left_attacks.iter().map(|s| (*s as u32, c.bass)));
    v.sort_unstable();
    v
}

fn check_step(a: (u8, u8), b: (u8, u8)) -> std::result::Result<(), String> {
    let (l, rr) = a;
    let (l2, r2) = b;
    if !(l < rr && l2 < r2) {
        return Err(format!("voice order {a:?}->{b:?}"));
    }
    if (r2 as i16 - rr as i16).abs() > 8 || (l2 as i16 - l as i16).abs() > 7 {
        return Err(format!("leap {a:?}->{b:?}"));
    }
    let similar = (l2 as i16 - l as i16) * (r2 as i16 - rr as i16) > 0;
    let perfect = matches!((r2 as i16 - l2 as i16).rem_euclid(12), 0 | 7);
    if similar && perfect {
        return Err(format!("similar motion into perfect {a:?}->{b:?}"));
    }
    if rr % 12 == 11 && r2 as i16 - rr as i16 != 1 {
        return Err(format!("leading tone {a:?}->{b:?}"));
    }
    Ok(())
}

pub(super) fn verify_voice_leading(book: &[Vec<&CellSnapshot>], r: &mut CheckReport) {
    let mut internal = 0u64;
    let mut adjacent = 0u64;
    for p in 0..4usize {
        for c in &book[p] {
            for w in c.right.windows(2) {
                if let Err(e) = check_step((c.bass, w[0]), (c.bass, w[1])) {
                    r.add("voice_leading", format!("cell {p}/{}: {e}", c.digit));
                }
                internal += 1;
            }
            for q in &book[(p + 1) % 4] {
                if let Err(e) = check_step((c.bass, *c.right.last().unwrap()), (q.bass, q.right[0]))
                {
                    r.add(
                        "voice_leading",
                        format!("edge {p}/{}->{}: {e}", c.digit, q.digit),
                    );
                }
                adjacent += 1;
            }
        }
    }
    r.counts.internal_steps = internal;
    r.counts.adjacent_pairs = adjacent;
    if internal != 320 {
        r.add(
            "voice_leading",
            format!("internal steps {internal}, expected 320 for R3"),
        );
    }
    if adjacent != 1024 {
        r.add(
            "voice_leading",
            format!("adjacent pairs {adjacent}, expected 1024"),
        );
    }
}
