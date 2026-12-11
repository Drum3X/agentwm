pub mod headless;
pub mod inhibit;
pub mod tty;
pub mod winit;

pub enum Backend {
    None,
    Winit(Box<winit::WinitData>),
    Headless(Box<headless::HeadlessData>),
    Tty(Box<tty::TtyData>),
}
