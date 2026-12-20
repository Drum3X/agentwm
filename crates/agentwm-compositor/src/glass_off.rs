//! Stands in for the glass when agentwm is built without it: there are no islands, and asking
//! for glass is turned down.

use std::time::Duration;

use smithay::{
    backend::renderer::{
        element::{Element, Id, RenderElement, UnderlyingStorage},
        utils::CommitCounter,
    },
    utils::{Buffer, Physical, Rectangle, Scale, Size},
};

use crate::{effects::AsGles, state::State};

#[derive(Default)]
pub struct Islands;

#[derive(Debug, Clone)]
pub enum View {}

pub enum GlassElement {}

impl GlassElement {
    pub fn of<R: AsGles>(
        _renderer: &mut R,
        _views: &[View],
        _scale: f64,
        _screen: Size<i32, Physical>,
        _first: usize,
        _turned: bool,
    ) -> Vec<GlassElement> {
        Vec::new()
    }
}

pub const PANELS: usize = 0;

pub type Lenses = Vec<()>;
pub enum LiquidElement {}
pub enum ControlElement {}
pub enum SweepElement {}

pub fn sweep_on<R: AsGles>(
    _renderer: &mut R,
    _output: &smithay::output::Output,
    _scale: f64,
    _screen: Size<i32, Physical>,
) -> Option<SweepElement> {
    None
}
pub type ControlView = ();

impl ControlElement {
    pub fn of<R>(
        _renderer: &mut R,
        _views: &[ControlView],
        _scale: f64,
        _screen: smithay::utils::Size<i32, smithay::utils::Physical>,
    ) -> Vec<ControlElement> {
        Vec::new()
    }
}

pub fn liquid_elements<R: AsGles>(
    _renderer: &mut R,
    _lenses: &Lenses,
    _scale: f64,
    _screen: Size<i32, Physical>,
    _turned: bool,
) -> Vec<LiquidElement> {
    Vec::new()
}

pub fn panel(_shapes: &[([f32; 4], f32)], _lens: bool) -> Option<View> {
    None
}

impl State {
    pub fn set_glass(&mut self, _output: String, _specs: Vec<agentwm_ipc::GlassSpec>, _slow: f64) {}
    pub fn step_glass(&mut self) {}
    pub fn glass_lenses(&self, _output: &str) -> Lenses {
        Vec::new()
    }
    pub fn glass_animating(&self, _now: Duration) -> bool {
        false
    }
    pub fn glass_off(&mut self) {}

    pub fn glass_button(&mut self, _button: u32, _pressed: bool) {}

    pub fn glass_state_changed(&mut self) {}

    pub fn pointer_on(&self, _output: &str) -> Option<[f32; 2]> {
        None
    }

    pub fn show_controls(&mut self, _output: Option<String>, _dark: bool) {}

    pub fn controls_take_button(&mut self, _pressed: bool) -> bool {
        false
    }

    pub fn controls_views(
        &mut self,
        _output: &str,
        _now: std::time::Duration,
        _scale: f32,
    ) -> Vec<ControlView> {
        Vec::new()
    }
}

impl Element for GlassElement {
    fn id(&self) -> &Id {
        match *self {}
    }
    fn current_commit(&self) -> CommitCounter {
        match *self {}
    }
    fn src(&self) -> Rectangle<f64, Buffer> {
        match *self {}
    }
    fn geometry(&self, _scale: Scale<f64>) -> Rectangle<i32, Physical> {
        match *self {}
    }
}

impl<R: AsGles> RenderElement<R> for GlassElement {
    fn draw(
        &self,
        _frame: &mut R::Frame<'_, '_>,
        _src: Rectangle<f64, Buffer>,
        _dst: Rectangle<i32, Physical>,
        _damage: &[Rectangle<i32, Physical>],
        _opaque_regions: &[Rectangle<i32, Physical>],
        _cache: Option<&smithay::utils::user_data::UserDataMap>,
    ) -> Result<(), R::Error> {
        match *self {}
    }

    fn underlying_storage(&self, _renderer: &mut R) -> Option<UnderlyingStorage<'_>> {
        match *self {}
    }
}
impl Element for LiquidElement {
    fn id(&self) -> &Id {
        match *self {}
    }
    fn current_commit(&self) -> CommitCounter {
        match *self {}
    }
    fn src(&self) -> Rectangle<f64, Buffer> {
        match *self {}
    }
    fn geometry(&self, _scale: Scale<f64>) -> Rectangle<i32, Physical> {
        match *self {}
    }
}

impl<R: AsGles> RenderElement<R> for LiquidElement {
    fn draw(
        &self,
        _frame: &mut R::Frame<'_, '_>,
        _src: Rectangle<f64, Buffer>,
        _dst: Rectangle<i32, Physical>,
        _damage: &[Rectangle<i32, Physical>],
        _opaque_regions: &[Rectangle<i32, Physical>],
        _cache: Option<&smithay::utils::user_data::UserDataMap>,
    ) -> Result<(), R::Error> {
        match *self {}
    }

    fn underlying_storage(&self, _renderer: &mut R) -> Option<UnderlyingStorage<'_>> {
        match *self {}
    }
}
impl Element for ControlElement {
    fn id(&self) -> &Id {
        match *self {}
    }
    fn current_commit(&self) -> CommitCounter {
        match *self {}
    }
    fn src(&self) -> Rectangle<f64, Buffer> {
        match *self {}
    }
    fn geometry(&self, _scale: Scale<f64>) -> Rectangle<i32, Physical> {
        match *self {}
    }
}

impl<R: AsGles> RenderElement<R> for ControlElement {
    fn draw(
        &self,
        _frame: &mut R::Frame<'_, '_>,
        _src: Rectangle<f64, Buffer>,
        _dst: Rectangle<i32, Physical>,
        _damage: &[Rectangle<i32, Physical>],
        _opaque_regions: &[Rectangle<i32, Physical>],
        _cache: Option<&smithay::utils::user_data::UserDataMap>,
    ) -> Result<(), R::Error> {
        match *self {}
    }

    fn underlying_storage(&self, _renderer: &mut R) -> Option<UnderlyingStorage<'_>> {
        match *self {}
    }
}

pub const OWN_UI: usize = 0;

#[derive(Debug, Clone)]
pub enum AcrylicElement {}

impl AcrylicElement {
    pub fn of<R>(
        _renderer: &mut R,
        _panel: crate::own_ui::acrylic::Acrylic,
        _slot: usize,
        _scale: f64,
        _screen: smithay::utils::Size<i32, smithay::utils::Physical>,
    ) -> Option<AcrylicElement> {
        None
    }

    pub fn light(&self) -> Option<f32> {
        match *self {}
    }
}

impl Element for AcrylicElement {
    fn id(&self) -> &Id {
        match *self {}
    }
    fn current_commit(&self) -> CommitCounter {
        match *self {}
    }
    fn src(&self) -> Rectangle<f64, Buffer> {
        match *self {}
    }
    fn geometry(&self, _scale: Scale<f64>) -> Rectangle<i32, Physical> {
        match *self {}
    }
}

impl<R: AsGles> RenderElement<R> for AcrylicElement {
    fn draw(
        &self,
        _frame: &mut R::Frame<'_, '_>,
        _src: Rectangle<f64, Buffer>,
        _dst: Rectangle<i32, Physical>,
        _damage: &[Rectangle<i32, Physical>],
        _opaque_regions: &[Rectangle<i32, Physical>],
        _cache: Option<&smithay::utils::user_data::UserDataMap>,
    ) -> Result<(), R::Error> {
        match *self {}
    }

    fn underlying_storage(&self, _renderer: &mut R) -> Option<UnderlyingStorage<'_>> {
        match *self {}
    }
}

pub fn own_elements<R>(
    _renderer: &mut R,
    _lens: &agentwm_gfx::liquid::Lens,
    _alpha: f32,
    _slot: usize,
    _scale: f64,
    _screen: smithay::utils::Size<i32, smithay::utils::Physical>,
    _turned: bool,
) -> (Vec<LiquidElement>, Option<f32>) {
    (Vec::new(), None)
}

pub fn surface_elements<R>(
    _renderer: &mut R,
    _surface: &smithay::reexports::wayland_server::protocol::wl_surface::WlSurface,
    _at: [f32; 2],
    _pointer: Option<[f32; 2]>,
    _scale: f64,
    _screen: smithay::utils::Size<i32, smithay::utils::Physical>,
    _turned: bool,
) -> (Vec<LiquidElement>, Vec<LiquidElement>, Vec<ControlElement>) {
    (Vec::new(), Vec::new(), Vec::new())
}

impl Element for SweepElement {
    fn id(&self) -> &Id {
        match *self {}
    }
    fn current_commit(&self) -> CommitCounter {
        match *self {}
    }
    fn src(&self) -> Rectangle<f64, Buffer> {
        match *self {}
    }
    fn geometry(&self, _scale: Scale<f64>) -> Rectangle<i32, Physical> {
        match *self {}
    }
}

impl<R: AsGles> RenderElement<R> for SweepElement {
    fn draw(
        &self,
        _frame: &mut R::Frame<'_, '_>,
        _src: Rectangle<f64, Buffer>,
        _dst: Rectangle<i32, Physical>,
        _damage: &[Rectangle<i32, Physical>],
        _opaque_regions: &[Rectangle<i32, Physical>],
        _cache: Option<&smithay::utils::user_data::UserDataMap>,
    ) -> Result<(), R::Error> {
        match *self {}
    }

    fn underlying_storage(&self, _renderer: &mut R) -> Option<UnderlyingStorage<'_>> {
        match *self {}
    }
}

pub fn warm_acrylic<R>(_renderer: &mut R) {}

pub fn set_tint(_tint: &agentwm_config::GlassTint) {}
