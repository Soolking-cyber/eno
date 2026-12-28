//! `src/lib/teachers/host.ts`; unit `area:teachers#3`, note `area-teachers-3.md`.
//!
//! `teacher.<base>`, the host of the teachers' sign-up form. `app` is `NEXT_PUBLIC_APP_URL` everywhere here.

#![warn(unused, clippy::all, clippy::todo)]

use std::borrow::Cow;

use eno_base::storefront_host::storefront_base_host;
use eno_base::teachers_constants::TEACHER_SUBDOMAIN;
use eno_base::teachers_surface::{
    FORUM_TEACHER_HOST, TEACHER_SIGNUP_ORIGIN, is_teacher_surface_path, teacher_surface_url,
};
use js_compat::text::to_lower_case;
use url::Url;

/// Empty when `app` names no host.
#[must_use]
pub fn teacher_host(app: Option<&str>) -> String {
    match storefront_base_host(app) {
        base if base.is_empty() => base,
        base => format!("{TEACHER_SUBDOMAIN}.{base}"),
    }
}

/// Whether a `Host` header names the teacher host. Its port does not count, so on an app with a port of its own this is never true.
#[must_use]
pub fn is_teacher_host(host: Option<&str>, app: Option<&str>) -> bool {
    let want = teacher_host(app);
    let Some(host) = host.filter(|host| !host.is_empty() && !want.is_empty()) else {
        return false;
    };
    let host = to_lower_case(host);
    let name = match host.rsplit_once(':') {
        Some((name, port)) if !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) => name,
        _ => &host,
    };
    name == want
}

fn scheme(app: Option<&str>) -> Option<String> {
    Some(Url::parse(app?).ok()?.scheme().to_owned())
}

/// `https://teacher.<base>`, or empty.
#[must_use]
pub fn teacher_origin(app: Option<&str>) -> String {
    let host = teacher_host(app);
    match scheme(app) {
        Some(scheme) if !host.is_empty() => format!("{scheme}://{host}"),
        _ => String::new(),
    }
}

/// The app's own origin without `www.`. An address without a host gives `scheme://`, as TypeScript does.
#[must_use]
pub fn apex_origin(app: Option<&str>) -> String {
    scheme(app).map_or_else(String::new, |scheme| {
        format!("{scheme}://{}", storefront_base_host(app))
    })
}

/// The link into the sign-up form from any page.
#[must_use]
pub fn teacher_join_url(app: Option<&str>) -> String {
    let origin = teacher_origin(app);
    if origin.is_empty() {
        "/teachers/join".to_owned()
    } else if teacher_host(app) == FORUM_TEACHER_HOST {
        format!("{TEACHER_SIGNUP_ORIGIN}/")
    } else {
        format!("{origin}/")
    }
}

/// On the services edition a link to a teacher page goes to eno.vn; every other link, and every link on eno.vn, comes back as it is.
#[must_use]
pub fn teacher_surface_href(href: &str, services: bool) -> Cow<'_, str> {
    let path = href.split(['?', '#']).next().unwrap_or(href);
    if services && href.starts_with('/') && is_teacher_surface_path(path) {
        teacher_surface_url(href).into()
    } else {
        href.into()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::Value;

    use super::*;

    /// Recorded by `oracle/pure.ts`, the links once in each edition.
    fn recorded() -> Value {
        serde_json::from_str(include_str!("../tests/fixtures/area-teachers-3-host.json")).unwrap()
    }

    #[test]
    fn hosts_as_the_typescript() {
        let recorded = recorded();
        let apps = recorded["apps"].as_array().unwrap();
        for case in apps {
            let app = case[0].as_str();
            let got = [
                teacher_host(app),
                teacher_origin(app),
                apex_origin(app),
                teacher_join_url(app),
            ];
            let want: Vec<String> = serde_json::from_value(case[1].clone()).unwrap();
            assert_eq!(got.as_slice(), want, "{app:?}");
        }
        let (mut yes, hosts) = (0, recorded["hosts"].as_array().unwrap());
        for case in hosts {
            let got = is_teacher_host(case[0].as_str(), case[1].as_str());
            assert_eq!(got, case[2], "{case}");
            yes += usize::from(got);
        }
        assert!(apps.len() > 40 && hosts.len() > 200 && yes > 10, "{yes}");
    }

    #[test]
    fn links_as_the_typescript() {
        let recorded = recorded();
        let links = recorded["links"].as_array().unwrap();
        for case in links {
            let href = case[0].as_str().unwrap();
            assert_eq!(*teacher_surface_href(href, false), case[1], "{href:?}");
            assert_eq!(*teacher_surface_href(href, true), case[2], "{href:?}");
        }
        assert!(links.len() > 30);
    }
}
