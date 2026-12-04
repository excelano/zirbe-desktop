// Author: David M. Anderson
// Built with AI assistance (Claude, Anthropic)

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Clock {
    TwelveHour,
    TwentyFourHour,
}

#[cfg(target_os = "linux")]
mod desktop {
    use zbus::blocking::{Connection, Proxy};
    use zbus::zvariant::OwnedValue;

    fn read(namespace: &str, key: &str) -> Option<OwnedValue> {
        let connection = Connection::session().ok()?;
        let settings = Proxy::new(
            &connection,
            "org.freedesktop.portal.Desktop",
            "/org/freedesktop/portal/desktop",
            "org.freedesktop.portal.Settings",
        )
        .ok()?;
        settings.call("ReadOne", &(namespace, key)).ok()
    }

    pub fn dark() -> Option<bool> {
        let scheme = u32::try_from(read("org.freedesktop.appearance", "color-scheme")?).ok()?;
        Some(scheme == 1)
    }

    pub fn twelve_hour() -> Option<bool> {
        let format = String::try_from(read("org.gnome.desktop.interface", "clock-format")?).ok()?;
        Some(format == "12h")
    }
}

#[cfg(target_os = "windows")]
mod desktop {
    use windows_registry::CURRENT_USER;

    pub fn dark() -> Option<bool> {
        let personalize = CURRENT_USER
            .open(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize")
            .ok()?;
        Some(personalize.get_u32("AppsUseLightTheme").ok()? == 0)
    }

    pub fn twelve_hour() -> Option<bool> {
        let format = CURRENT_USER
            .open(r"Control Panel\International")
            .ok()?
            .get_string("sShortTime")
            .ok()?;
        Some(super::twelve_hour_pattern(&format))
    }
}

#[cfg(any(target_os = "windows", test))]
fn twelve_hour_pattern(format: &str) -> bool {
    let mut quoted = false;
    for c in format.chars() {
        match c {
            '\'' => quoted = !quoted,
            'h' if !quoted => return true,
            'H' if !quoted => return false,
            _ => {}
        }
    }
    false
}

#[cfg(any(target_os = "linux", target_os = "windows"))]
pub fn dark() -> Option<bool> {
    desktop::dark()
}

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
pub fn dark() -> Option<bool> {
    None
}

pub fn clock() -> Clock {
    #[cfg(any(target_os = "linux", target_os = "windows"))]
    if desktop::twelve_hour() == Some(true) {
        return Clock::TwelveHour;
    }
    Clock::TwentyFourHour
}

#[cfg(test)]
mod tests {
    use super::twelve_hour_pattern;

    #[test]
    fn a_windows_time_pattern_is_twelve_hour_when_it_counts_hours_in_lowercase() {
        assert!(twelve_hour_pattern("h:mm tt"));
        assert!(twelve_hour_pattern("hh:mm tt"));
        assert!(!twelve_hour_pattern("HH:mm"));
        assert!(!twelve_hour_pattern("H.mm"));
        assert!(!twelve_hour_pattern("'h' HH:mm"));
    }
}
