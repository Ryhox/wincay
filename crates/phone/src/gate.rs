//! Whether phones can reach this PC: which number it has in the network, and whether Windows' firewall lets them in. Only an
//! administrator may change the firewall, so for that our program is started once more, and Windows asks the user before.
use journal::{Error, Result};
use std::ffi::c_void;
use std::net::Ipv4Addr;
use std::path::Path;
use windows::Win32::Foundation::{CloseHandle, ERROR_CANCELLED, HANDLE};
use windows::Win32::NetworkManagement::IpHelper::*;
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::NetworkManagement::WindowsFirewall::*;
use windows::Win32::Networking::WinSock::{AF_INET, SOCKADDR_IN};
use windows::Win32::System::Com::*;
use windows::Win32::System::Ole::IEnumVARIANT;
use windows::Win32::System::Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Shell::{SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW};
use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;
use windows::core::*;

const CABLE: u32 = 6;
const WIFI: u32 = 71;

/// A connection of this PC. `way`: it leads to a router, and `metric`: the smaller, the more Windows likes it.
#[derive(Clone, Copy, Debug)]
struct Link { kind: u32, way: bool, metric: u32, at: Ipv4Addr }

/// The one a phone in the same network can reach. Tunnels and the networks of virtual machines lead somewhere else.
fn best(all: &[Link]) -> Option<Ipv4Addr> {
    let real = |l: &&Link| matches!(l.kind, CABLE | WIFI) && !l.at.is_loopback() && !l.at.is_link_local() && !l.at.is_unspecified();
    all.iter().filter(real).min_by_key(|l| (!l.way, l.metric)).map(|l| l.at)
}

pub fn address() -> Option<Ipv4Addr> {
    let (mut size, mut all) = (16u32 << 10, vec![]);
    for _ in 0..3 {
        all.resize(size as usize / 8 + 1, 0u64);
        let first = all.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
        let code = unsafe { GetAdaptersAddresses(AF_INET.0 as u32, GAA_FLAG_INCLUDE_GATEWAYS | GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER, None, Some(first), &mut size) };
        if code == 111 { continue }
        if code != 0 { return None }
        let (mut links, mut a) = (vec![], first.cast_const());
        // Safe: Windows has just filled the list, and it lies in `all` until the end of this function.
        while let Some(l) = unsafe { a.as_ref() } {
            let at = unsafe { l.FirstUnicastAddress.as_ref().and_then(|u| u.Address.lpSockaddr.cast::<SOCKADDR_IN>().as_ref()).map(|s| Ipv4Addr::from(u32::from_be(s.sin_addr.S_un.S_addr))) };
            if let Some(at) = at && l.OperStatus == IfOperStatusUp { links.push(Link { kind: l.IfType, way: !l.FirstGatewayAddress.is_null(), metric: l.Ipv4Metric, at }); }
            a = l.Next;
        }
        return best(&links)
    }
    None
}

/// Calls `tell` on another thread whenever this PC gets another number, for example in another network. Until it is dropped.
pub struct Changes { handle: HANDLE, _tell: Box<Tell> }
type Tell = Box<dyn Fn() + Send + Sync>;

/// Safe: Windows does not care which thread ends it.
unsafe impl Send for Changes {}

unsafe extern "system" fn changed(tell: *const c_void, _: *const MIB_UNICASTIPADDRESS_ROW, _: MIB_NOTIFICATION_TYPE) {
    // Safe: it lives as long as `Changes`, and dropping that waits until nobody is in here any more.
    if let Some(t) = unsafe { tell.cast::<Tell>().as_ref() } { t(); }
}

impl Changes {
    pub fn new(tell: impl Fn() + Send + Sync + 'static) -> Result<Self> {
        let (mut handle, tell) = (HANDLE::default(), Box::new(Box::new(tell) as Tell));
        unsafe { NotifyUnicastIpAddressChange(AF_INET, Some(changed), Some((&raw const *tell).cast()), 0, &mut handle).ok()?; }
        Ok(Self { handle, _tell: tell })
    }
}

impl Drop for Changes { fn drop(&mut self) { unsafe { let _ = CancelMibChangeNotify2(self.handle); } } }

/// Whether the firewall lets others in the network reach this program. Call it on a thread with COM.
pub fn is_open(program: &Path, port: u16) -> Result<bool> {
    unsafe {
        let m: INetFwMgr = CoCreateInstance(&NetFwMgr, None, CLSCTX_INPROC_SERVER)?;
        let (mut allowed, mut only) = (VARIANT::default(), VARIANT::default());
        // No address stands for all of this PC. Windows does not take a star here.
        m.IsPortAllowed(&BSTR::from(program.to_str().unwrap_or_default()), NET_FW_IP_VERSION_V4, port as i32, &BSTR::new(), NET_FW_IP_PROTOCOL_UDP, &mut allowed, &mut only)?;
        // Windows says yes as soon as the program may do anything at all. So the rule has to be ours, unless nothing is guarded.
        Ok(bool::try_from(&allowed)? && (has_rule(program) || !is_guarded()?))
    }
}

/// Whether the firewall is on in the network this PC is in now.
fn is_guarded() -> Result<bool> {
    unsafe {
        let all: INetFwPolicy2 = CoCreateInstance(&NetFwPolicy2, None, CLSCTX_INPROC_SERVER)?;
        let now = all.CurrentProfileTypes()?;
        for kind in [NET_FW_PROFILE2_DOMAIN, NET_FW_PROFILE2_PRIVATE, NET_FW_PROFILE2_PUBLIC] { if now & kind.0 != 0 && all.get_FirewallEnabled(kind)?.as_bool() { return Ok(true) } }
        Ok(false)
    }
}

/// Lets devices in the same network reach this program, and nobody else. Needs the rights of an administrator, so Windows
/// has asked the user before. Older rules for the program go, because one that forbids it would win.
pub fn open(program: &Path) -> Result<()> {
    let path = program.to_str().ok_or(Error::new("The path of the program has letters that Windows' firewall does not know"))?;
    unsafe {
        let all: INetFwPolicy2 = CoCreateInstance(&NetFwPolicy2, None, CLSCTX_INPROC_SERVER)?;
        let rules = all.Rules()?;
        remove(&rules, path)?;
        let r: INetFwRule = CoCreateInstance(&NetFwRule, None, CLSCTX_INPROC_SERVER)?;
        r.SetName(&BSTR::from(NAME))?;
        r.SetDescription(&BSTR::from("Lets phones in the same network exchange files with this PC. Wincay's own settings switch it on."))?;
        r.SetApplicationName(&BSTR::from(path))?;
        r.SetProtocol(NET_FW_IP_PROTOCOL_ANY.0)?;
        r.SetDirection(NET_FW_RULE_DIR_IN)?;
        r.SetRemoteAddresses(&BSTR::from("LocalSubnet"))?;
        r.SetProfiles(NET_FW_PROFILE2_ALL.0)?;
        r.SetAction(NET_FW_ACTION_ALLOW)?;
        r.SetEnabled(windows::Win32::Foundation::VARIANT_TRUE)?;
        Ok(rules.Add(&r)?)
    }
}

/// Takes that back. Also needs the rights of an administrator.
pub fn close(program: &Path) -> Result<()> {
    unsafe { let all: INetFwPolicy2 = CoCreateInstance(&NetFwPolicy2, None, CLSCTX_INPROC_SERVER)?; remove(&all.Rules()?, program.to_str().unwrap_or_default()) }
}

/// Whether the rule for this program is there.
pub fn has_rule(program: &Path) -> bool {
    let read = || -> Result<bool> {
        unsafe {
            let all: INetFwPolicy2 = CoCreateInstance(&NetFwPolicy2, None, CLSCTX_INPROC_SERVER)?;
            let r = all.Rules()?.Item(&BSTR::from(NAME))?;
            Ok(r.Protocol()? == NET_FW_IP_PROTOCOL_ANY.0 && String::from_utf16_lossy(&r.ApplicationName()?).eq_ignore_ascii_case(program.to_str().unwrap_or_default()))
        }
    };
    read().unwrap_or(false)
}

/// Starts this program as an administrator and waits until it is done. False: the user has said no. Call it on a thread with COM.
pub fn raise(program: &Path, word: &str) -> Result<bool> {
    let (file, word) = (HSTRING::from(program), HSTRING::from(word));
    let mut i = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32, fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC, lpVerb: w!("runas"), lpFile: PCWSTR(file.as_ptr()), lpParameters: PCWSTR(word.as_ptr()), nShow: SW_HIDE.0,
        ..Default::default()
    };
    unsafe {
        if let Err(e) = ShellExecuteExW(&mut i) { return if e.code() == ERROR_CANCELLED.to_hresult() { Ok(false) } else { Err(e.into()) } }
        let mut code = 1;
        WaitForSingleObject(i.hProcess, INFINITE);
        let read = GetExitCodeProcess(i.hProcess, &mut code);
        let _ = CloseHandle(i.hProcess);
        read?;
        if code == 0 { Ok(true) } else { Err(Error::new("The program with the rights of an administrator could not change the firewall")) }
    }
}

const NAME: &str = "Wincay, files with phones";

/// Takes every rule about this program away. A name can stand for several rules, also of other programs, so each one that
/// is not about us gets another name for a moment.
unsafe fn remove(rules: &INetFwRules, path: &str) -> Result<()> {
    unsafe {
        let all: IEnumVARIANT = rules._NewEnum()?.cast()?;
        let mut ours = vec![];
        loop {
            let (mut v, mut n) = ([VARIANT::default()], 0);
            if all.Next(&mut v, &mut n).is_err() || n == 0 { break }
            let Ok(r) = IDispatch::try_from(&v[0]).and_then(|d| d.cast::<INetFwRule>()) else { continue };
            if r.ApplicationName().is_ok_and(|a| String::from_utf16_lossy(&a).eq_ignore_ascii_case(path)) { ours.push(r); }
        }
        for (i, r) in ours.iter().enumerate() {
            // Rules are taken away by name, so this one gets one that nobody else has.
            let name = BSTR::from(format!("Wincay {} {i}", std::process::id()));
            r.SetName(&name)?;
            rules.Remove(&name)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only reads. What Windows says depends on the PC, but it has to say something.
    #[test]
    fn windows_tells_whether_a_program_is_let_in() {
        let _com = crate::Com::new(COINIT_APARTMENTTHREADED);
        let nobody = Path::new(r"C:\Nobody\has this.exe");
        assert!(is_open(nobody, 47321).is_ok());
        assert!(!has_rule(nobody));
    }

    #[test]
    fn a_phone_is_told_the_address_it_can_reach() {
        let link = |kind, way, metric, at: [u8; 4]| Link { kind, way, metric, at: at.into() };
        let (tunnel, machine, wifi, cable) = (link(53, true, 1, [10, 8, 0, 2]), link(CABLE, false, 5, [172, 20, 0, 1]), link(WIFI, true, 45, [192, 168, 1, 7]), link(CABLE, true, 25, [192, 168, 1, 8]));
        assert_eq!(best(&[tunnel, machine, wifi]), Some(wifi.at));
        assert_eq!(best(&[wifi, cable]), Some(cable.at));
        assert_eq!(best(&[machine]), Some(machine.at), "a hotspot without a router is better than nothing");
        assert_eq!(best(&[tunnel, link(CABLE, true, 1, [169, 254, 3, 4]), link(24, true, 1, [127, 0, 0, 1])]), None);
    }
}
