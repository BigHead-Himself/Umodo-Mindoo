//! Pictures of Mindoo with made-up data: `look <folder> [scene…]`, as `umodo_try::pictures` describes them.

fn main() {
    umodo_mindoo::daemon::OFF.store(true, std::sync::atomic::Ordering::Relaxed);
    umodo_try::pictures(vec![umodo_mindoo::app]);
}
