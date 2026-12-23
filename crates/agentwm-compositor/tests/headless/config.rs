//! Config reloads and errors.

use std::time::Duration;

use agentwm_ipc::{Reply, Request};

use crate::measure::reddish;
use crate::support::{Agentwm, Image};

fn greenish([r, g, b]: [u8; 3]) -> bool {
    g > 80 && r < 60 && b < 90
}

/// Whether the notice at the top of the screen has an icon of `colour` (red for an error,
/// green for a note): enough such pixels where it lies.
fn notice_icon(shot: &Image, colour: fn([u8; 3]) -> bool) -> bool {
    let mut n = 0;
    for y in (16..320).step_by(2) {
        for x in (300..980).step_by(2) {
            n += usize::from(colour(shot.rgb(x, y)));
        }
    }
    n > 40
}

#[test]
fn config_reloads_by_itself_and_errors_show_on_screen() {
    let agentwm = Agentwm::start("hot-reload", "");
    let cfg = agentwm.dir.join("cfg/agentwm/config.toml");
    agentwm.spawn_client("blue", "0000ff");
    agentwm.expect_geometry("blue", (8, 8, 628, 704));

    // No reload command: agentwm notices the file changed.
    std::fs::write(&cfg, "[layout]\nouter_gap = 40\n").unwrap();
    agentwm.expect_geometry("blue", (40, 40, 596, 640));
    agentwm.wait_for(
        |shot| notice_icon(shot, greenish),
        "a green 'reloaded' notice",
    );

    // A broken file keeps the old settings and shows the error until it is fixed.
    std::fs::write(&cfg, "[layout]\nouter_gap = \"wide\"\n").unwrap();
    agentwm.wait_for(|shot| notice_icon(shot, reddish), "a red error notice");
    assert_eq!(
        agentwm.send(Request::Version),
        Reply::Version {
            version: env!("CARGO_PKG_VERSION").into()
        }
    );
    agentwm.expect_geometry("blue", (40, 40, 596, 640));
    std::thread::sleep(Duration::from_millis(3000));
    assert!(
        notice_icon(&agentwm.screenshot(), reddish),
        "errors stay up"
    );

    std::fs::write(&cfg, "[layout]\nouter_gap = 20\n").unwrap();
    agentwm.expect_geometry("blue", (20, 20, 616, 680));
    agentwm.wait_for(
        |shot| notice_icon(shot, greenish) && !notice_icon(shot, reddish),
        "the error replaced by 'reloaded'",
    );
}

#[test]
fn a_broken_config_at_start_falls_back_to_the_defaults() {
    let agentwm = Agentwm::start("broken-start", "[layout]\ngap = [1, 2]\n");
    agentwm.wait_for(|shot| notice_icon(shot, reddish), "a red error notice");
    agentwm.spawn_client("blue", "0000ff");
    agentwm.expect_geometry("blue", (8, 8, 628, 704));
}
