//! What a screen reader sees: the same list of spots that mouse and keyboard work with. Windows calls these
//! on the window's own thread, between two messages; `Agile = false` keeps it that way.
#![allow(non_upper_case_globals)] // The names of the constants come from Windows.
use crate::app::App;
use crate::spot::{Role, State};
use crate::with;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::{ClientToScreen, ScreenToClient};
use windows::Win32::System::Com::SAFEARRAY;
use windows::Win32::System::Ole::{SafeArrayCreateVector, SafeArrayPutElement};
use windows::Win32::System::Variant::{VARIANT, VT_I4};
use windows::Win32::UI::Accessibility::*;
use windows::core::*;

/// What happened since a screen reader was last told.
#[derive(Default)]
pub struct News { pub rebuilt: bool, pub focus: Option<usize>, pub changed: Vec<usize> }

/// A window handle as a number, because the macro below only takes types without pointers.
#[derive(Clone, Copy)]
struct Handle(isize);
impl Handle {
    fn of(h: HWND) -> Self { Self(h.0 as isize) }
    fn get(self) -> HWND { HWND(self.0 as _) }
}

#[implement(IRawElementProviderSimple, IRawElementProviderFragment, IRawElementProviderFragmentRoot, Agile = false)]
struct Window(Handle);

/// One spot. `round` tells whether the list is still the one it belongs to.
#[implement(IRawElementProviderSimple, IRawElementProviderFragment, IInvokeProvider, IToggleProvider, ISelectionItemProvider, IRangeValueProvider, IValueProvider, Agile = false)]
struct Item { window: Handle, round: u32, at: usize }

const OPTIONS: ProviderOptions = ProviderOptions(ProviderOptions_ServerSideProvider.0 | ProviderOptions_UseComThreading.0);

/// Success without a value, which is how these interfaces say "there is none".
fn none<T>() -> Result<T> { Err(Error::empty()) }

fn gone() -> Error { HRESULT(UIA_E_ELEMENTNOTAVAILABLE as i32).into() }

fn busy() -> Error { E_FAIL.into() }

/// Answers WM_GETOBJECT.
pub fn answer(h: HWND, w: WPARAM, l: LPARAM) -> LRESULT {
    let window: IRawElementProviderSimple = Window(Handle::of(h)).into();
    unsafe { UiaReturnRawElementProvider(h, w, l, &window) }
}

/// Passes the news on, if anyone listens. Must not be called while the app is in use, because the listener
/// asks back at once.
pub fn tell(h: HWND) {
    let Some((news, round)) = with(|a| (std::mem::take(&mut a.news), a.round)) else { return };
    let window = Handle::of(h);
    unsafe {
        if !UiaClientsAreListening().as_bool() { return }
        let item = |at| -> IRawElementProviderSimple { Item { window, round, at }.into() };
        if news.rebuilt { let _ = UiaRaiseStructureChangedEvent(&IRawElementProviderSimple::from(Window(window)), StructureChangeType_ChildrenInvalidated, std::ptr::null_mut(), 0); }
        for at in news.changed {
            let Some(state) = with(|a| a.spots.get(at).map(|s| ((s.get)(&a.model), s.role))).flatten() else { continue };
            let _ = match state {
                (State::On(on), Role::Switch | Role::Check) => UiaRaiseAutomationPropertyChangedEvent(&item(at), UIA_ToggleToggleStatePropertyId, &VARIANT::from(!on as i32), &VARIANT::from(on as i32)),
                (State::On(true), _) => UiaRaiseAutomationEvent(&item(at), UIA_SelectionItem_ElementSelectedEventId),
                (State::Text(text), Role::Text) => UiaRaiseAutomationPropertyChangedEvent(&item(at), UIA_NamePropertyId, &VARIANT::default(), &VARIANT::from(text.as_str())),
                (State::Plain, Role::Button) => UiaRaiseAutomationPropertyChangedEvent(&item(at), UIA_IsEnabledPropertyId, &VARIANT::from(false), &VARIANT::from(true)),
                (State::Share(_, text) | State::Text(text), _) => UiaRaiseAutomationPropertyChangedEvent(&item(at), UIA_ValueValuePropertyId, &VARIANT::default(), &VARIANT::from(text.as_str())),
                _ => Ok(()),
            };
        }
        if let Some(at) = news.focus { let _ = UiaRaiseAutomationEvent(&item(at), UIA_AutomationFocusChangedEventId); }
    }
}

fn item(window: Handle, pick: impl FnOnce(&App) -> Option<usize>) -> Result<IRawElementProviderFragment> {
    match with(|a| pick(a).map(|at| (at, a.round))) {
        Some(Some((at, round))) => Ok(Item { window, round, at }.into()),
        Some(None) => none(),
        None => Err(busy()),
    }
}

impl IRawElementProviderSimple_Impl for Window_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> { Ok(OPTIONS) }
    fn GetPatternProvider(&self, _: UIA_PATTERN_ID) -> Result<IUnknown> { none() }
    /// Windows knows the rest about a window by itself.
    fn GetPropertyValue(&self, _: UIA_PROPERTY_ID) -> Result<VARIANT> { Ok(VARIANT::default()) }
    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> { unsafe { UiaHostProviderFromHwnd(self.0.get()) } }
}

impl IRawElementProviderFragment_Impl for Window_Impl {
    fn Navigate(&self, to: NavigateDirection) -> Result<IRawElementProviderFragment> {
        let all = |a: &App| (0..a.spots.len()).filter(|&i| a.readable(i)).collect::<Vec<_>>();
        match to {
            NavigateDirection_FirstChild => item(self.0, |a| all(a).first().copied()),
            NavigateDirection_LastChild => item(self.0, |a| all(a).last().copied()),
            _ => none(),
        }
    }
    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> { Ok(std::ptr::null_mut()) }
    fn BoundingRectangle(&self) -> Result<UiaRect> { Ok(UiaRect::default()) }
    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> { Ok(std::ptr::null_mut()) }
    fn SetFocus(&self) -> Result<()> { Ok(()) }
    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> { Ok(self.to_interface()) }
}

impl IRawElementProviderFragmentRoot_Impl for Window_Impl {
    fn ElementProviderFromPoint(&self, x: f64, y: f64) -> Result<IRawElementProviderFragment> {
        let mut p = POINT { x: x as i32, y: y as i32 };
        unsafe { let _ = ScreenToClient(self.0.get(), &mut p); }
        item(self.0, |a| { let (x, y) = a.dip(p); a.under(x, y) }).or_else(|_| Ok(self.to_interface()))
    }
    fn GetFocus(&self) -> Result<IRawElementProviderFragment> { item(self.0, App::focused) }
}

impl Item {
    fn ask<T>(&self, f: impl FnOnce(&mut App, usize) -> Result<T>) -> Result<T> {
        with(|a| if a.round == self.round && self.at < a.spots.len() { f(a, self.at) } else { Err(gone()) }).unwrap_or_else(|| Err(busy()))
    }

    fn state(&self) -> Result<State> { self.ask(|a, i| Ok((a.spots[i].get)(&a.model))) }

    /// Does something and passes on what changed.
    fn act(&self, f: impl FnOnce(&mut App, usize) -> journal::Result<()>) -> Result<()> {
        self.ask(|a, i| Ok(f(a, i)?))?;
        tell(self.window.get());
        Ok(())
    }
}

impl IRawElementProviderSimple_Impl for Item_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> { Ok(OPTIONS) }

    fn GetPatternProvider(&self, id: UIA_PATTERN_ID) -> Result<IUnknown> {
        let role = self.ask(|a, i| Ok(a.spots[i].role))?;
        Ok(match (id, role) {
            (UIA_InvokePatternId, Role::Button | Role::Tab | Role::Field) => self.to_interface::<IInvokeProvider>().cast()?,
            (UIA_TogglePatternId, Role::Switch | Role::Check) => self.to_interface::<IToggleProvider>().cast()?,
            (UIA_SelectionItemPatternId, Role::Choice | Role::Tab) => self.to_interface::<ISelectionItemProvider>().cast()?,
            (UIA_RangeValuePatternId, Role::Slider) => self.to_interface::<IRangeValueProvider>().cast()?,
            (UIA_ValuePatternId, Role::Slider | Role::Field) => self.to_interface::<IValueProvider>().cast()?,
            _ => return none(),
        })
    }

    fn GetPropertyValue(&self, id: UIA_PROPERTY_ID) -> Result<VARIANT> {
        self.ask(|a, i| {
            let s = &a.spots[i];
            Ok(match id {
                UIA_NamePropertyId => match (s.role, (s.get)(&a.model)) { (Role::Text, State::Text(t)) => t.as_str().into(), _ => s.name.as_str().into() },
                UIA_HelpTextPropertyId => s.help.as_str().into(),
                UIA_ControlTypePropertyId => match s.role {
                    Role::Button | Role::Switch => UIA_ButtonControlTypeId,
                    Role::Choice => UIA_RadioButtonControlTypeId,
                    Role::Check => UIA_CheckBoxControlTypeId,
                    Role::Slider => UIA_SliderControlTypeId,
                    Role::Tab => UIA_ListItemControlTypeId,
                    Role::Field => UIA_EditControlTypeId,
                    Role::Heading | Role::Text => UIA_TextControlTypeId,
                }.0.into(),
                UIA_HeadingLevelPropertyId if s.role == Role::Heading => HeadingLevel1.0.into(),
                UIA_IsKeyboardFocusablePropertyId => a.useful(i).into(),
                UIA_HasKeyboardFocusPropertyId => (a.focused() == Some(i)).into(),
                UIA_IsEnabledPropertyId => ((s.get)(&a.model) != State::Locked).into(),
                UIA_IsControlElementPropertyId | UIA_IsContentElementPropertyId => true.into(),
                UIA_IsOffscreenPropertyId => (!a.seen(i)).into(),
                _ => VARIANT::default(),
            })
        })
    }

    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> { none() }
}

impl IRawElementProviderFragment_Impl for Item_Impl {
    fn Navigate(&self, to: NavigateDirection) -> Result<IRawElementProviderFragment> {
        self.ask(|_, _| Ok(()))?;
        let at = self.at;
        match to {
            NavigateDirection_Parent => Ok(Window(self.window).into()),
            NavigateDirection_NextSibling => item(self.window, |a| (at + 1..a.spots.len()).find(|&i| a.readable(i))),
            NavigateDirection_PreviousSibling => item(self.window, |a| (0..at).rev().find(|&i| a.readable(i))),
            _ => none(),
        }
    }

    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
        unsafe {
            let id = SafeArrayCreateVector(VT_I4, 0, 3);
            for (i, n) in [UiaAppendRuntimeId as i32, self.round as i32, self.at as i32].iter().enumerate() { SafeArrayPutElement(id, &(i as i32), (&raw const *n).cast())?; }
            Ok(id)
        }
    }

    fn BoundingRectangle(&self) -> Result<UiaRect> {
        let (r, scale) = self.ask(|a, i| Ok((a.on_window(i), a.scale())))?;
        let mut p = POINT::default();
        unsafe { let _ = ClientToScreen(self.window.get(), &mut p); }
        let px = |v: f32| (v * scale) as f64;
        Ok(UiaRect { left: p.x as f64 + px(r.x), top: p.y as f64 + px(r.y), width: px(r.w), height: px(r.h) })
    }

    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> { Ok(std::ptr::null_mut()) }
    fn SetFocus(&self) -> Result<()> { self.act(|a, i| a.set_focus(Some(i))) }
    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> { Ok(Window(self.window).into()) }
}

impl IInvokeProvider_Impl for Item_Impl {
    fn Invoke(&self) -> Result<()> { self.act(App::activate) }
}

impl IToggleProvider_Impl for Item_Impl {
    fn Toggle(&self) -> Result<()> { self.act(App::activate) }
    fn ToggleState(&self) -> Result<ToggleState> { Ok(if self.state()? == State::On(true) { ToggleState_On } else { ToggleState_Off }) }
}

impl ISelectionItemProvider_Impl for Item_Impl {
    fn Select(&self) -> Result<()> { self.act(App::activate) }
    fn AddToSelection(&self) -> Result<()> { self.Select() }
    fn RemoveFromSelection(&self) -> Result<()> { Err(HRESULT(UIA_E_INVALIDOPERATION as i32).into()) }
    fn IsSelected(&self) -> Result<BOOL> { Ok((self.state()? == State::On(true)).into()) }
    fn SelectionContainer(&self) -> Result<IRawElementProviderSimple> { Ok(Window(self.window).into()) }
}

/// Sliders go from 0 to 100 here; what the number means is said by the text below.
impl IRangeValueProvider_Impl for Item_Impl {
    fn SetValue(&self, v: f64) -> Result<()> { self.act(|a, i| a.set_share(i, (v / 100.0) as f32)) }
    fn Value(&self) -> Result<f64> { Ok(match self.state()? { State::Share(s, _) => s as f64 * 100.0, _ => 0.0 }) }
    fn IsReadOnly(&self) -> Result<BOOL> { Ok(false.into()) }
    fn Maximum(&self) -> Result<f64> { Ok(100.0) }
    fn Minimum(&self) -> Result<f64> { Ok(0.0) }
    fn LargeChange(&self) -> Result<f64> { Ok(10.0) }
    fn SmallChange(&self) -> Result<f64> { Ok(1.0) }
}

impl IValueProvider_Impl for Item_Impl {
    fn SetValue(&self, v: &PCWSTR) -> Result<()> { let text = unsafe { v.to_string()? }; self.act(|a, i| a.put(i, &text)) }
    fn Value(&self) -> Result<BSTR> { Ok(match self.state()? { State::Share(_, t) | State::Text(t) => t.into(), _ => BSTR::new() }) }
    fn IsReadOnly(&self) -> Result<BOOL> { self.ask(|a, i| Ok((a.spots[i].role != Role::Field).into())) }
}
