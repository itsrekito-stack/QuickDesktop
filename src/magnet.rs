use crate::model::State;
use windows_sys::Win32::{
    Foundation::{POINT, RECT},
    Graphics::Gdi::*,
    UI::Input::KeyboardAndMouse::*,
};
const RANGE: i32 = 12;
const GAP: i32 = 8;

fn nearest(raw: i32, best: &mut i32, candidates: &[i32]) {
    for &c in candidates {
        if (c - raw).abs() <= RANGE && (*best == i32::MAX || (c - raw).abs() < (*best - raw).abs())
        {
            *best = c
        }
    }
}
fn snap(state: &State, index: usize, x: i32, y: i32, work: RECT) -> (i32, i32) {
    let (w, h) = state.groups[index].visible_size();
    let (mut sx, mut sy) = (i32::MAX, i32::MAX);
    nearest(x, &mut sx, &[work.left, work.right - w]);
    nearest(y, &mut sy, &[work.top, work.bottom - h]);
    for (i, g) in state.groups.iter().enumerate() {
        if i == index {
            continue;
        }
        let (gw, gh) = g.visible_size();
        let reach = RANGE + GAP;
        if y + h + reach >= g.y && y <= g.y + gh + reach {
            nearest(
                x,
                &mut sx,
                &[g.x, g.x + gw - w, g.x + gw + GAP, g.x - w - GAP],
            );
        }
        if x + w + reach >= g.x && x <= g.x + gw + reach {
            nearest(
                y,
                &mut sy,
                &[g.y, g.y + gh - h, g.y + gh + GAP, g.y - h - GAP],
            );
        }
    }
    (
        if sx == i32::MAX { x } else { sx },
        if sy == i32::MAX { y } else { sy },
    )
}

pub unsafe fn position(state: &State, i: usize, x: i32, y: i32, p: POINT) -> (i32, i32) {
    if !state.magnets || GetKeyState(VK_SHIFT as i32) < 0 {
        return (x, y);
    }
    let mut m: MONITORINFO = std::mem::zeroed();
    m.cbSize = std::mem::size_of::<MONITORINFO>() as _;
    if GetMonitorInfoW(MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST), &mut m) == 0 {
        return (x, y);
    }
    snap(state, i, x, y, m.rcWork)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Group;
    #[test]
    fn aligned_and_sideways() {
        let mut state = State::default();
        state.groups.push(Group {
            x: 300,
            y: 300,
            ..Group::default()
        });
        let work = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1040,
        };
        assert_eq!(snap(&state, 0, 704, 291, work), (708, 300));
        assert_eq!(snap(&state, 0, 1509, 731, work), (1520, 740));
        assert_eq!(snap(&state, 0, 925, 296, work), (925, 296));
        state.groups[1].vertical = true;
        state.groups[1].collapsed = true;
        assert_eq!(snap(&state, 0, 349, 302, work), (348, 300));
        assert_eq!(snap(&state, 0, 300, 617, work), (300, 608));
    }
}
