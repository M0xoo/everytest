//! The pages for browsers. They are files in `web/`, and ask for everything they show under `/v1`.

use hyper::{
    Response,
    header::{CACHE_CONTROL, CONTENT_SECURITY_POLICY, CONTENT_TYPE, HeaderName, HeaderValue, X_CONTENT_TYPE_OPTIONS},
};

use crate::http::{Answer, whole};

/// Where the files are that the pages are made of. Every other address is a page.
const FILES: &str = "/-/";

/// Only what comes from here runs and is shown, and no other page can put these in a frame.
const POLICY: &str = "default-src 'none'; script-src 'self'; style-src 'self'; font-src 'self'; connect-src 'self'; \
                      img-src 'self' data:; form-action 'self'; frame-ancestors 'none'; base-uri 'none'";

const JAVASCRIPT: &str = "text/javascript; charset=utf-8";
const FONT: &str = "font/woff2";

/// What a browser gets that asks for `path`. The page itself finds out what to show there.
pub fn answer(path: &str) -> Option<Answer> {
    let (kind, content): (_, &'static [u8]) = match path.strip_prefix(FILES) {
        None => ("text/html; charset=utf-8", include_bytes!("../web/page.html")),
        Some("style.css") => ("text/css; charset=utf-8", include_bytes!("../web/style.css")),
        Some("icon.svg") => ("image/svg+xml", include_bytes!("../web/icon.svg")),
        Some("keys.js") => (JAVASCRIPT, include_bytes!("../web/keys.js")),
        Some("main.js") => (JAVASCRIPT, include_bytes!("../web/main.js")),
        Some("machines.js") => (JAVASCRIPT, include_bytes!("../web/machines.js")),
        Some("join.js") => (JAVASCRIPT, include_bytes!("../web/join.js")),
        Some("page.js") => (JAVASCRIPT, include_bytes!("../web/page.js")),
        Some("people.js") => (JAVASCRIPT, include_bytes!("../web/people.js")),
        Some("recording.js") => (JAVASCRIPT, include_bytes!("../web/recording.js")),
        Some("replay.js") => (JAVASCRIPT, include_bytes!("../web/replay.js")),
        Some("run.js") => (JAVASCRIPT, include_bytes!("../web/run.js")),
        Some("runs.js") => (JAVASCRIPT, include_bytes!("../web/runs.js")),
        Some("sign-in.js") => (JAVASCRIPT, include_bytes!("../web/sign-in.js")),
        Some("tests.js") => (JAVASCRIPT, include_bytes!("../web/tests.js")),
        Some("webhooks.js") => (JAVASCRIPT, include_bytes!("../web/webhooks.js")),
        Some("words.js") => (JAVASCRIPT, include_bytes!("../web/words.js")),
        Some("inter.woff2") => (FONT, include_bytes!("../web/fonts/inter.woff2")),
        Some("geist-mono.woff2") => (FONT, include_bytes!("../web/fonts/geist-mono.woff2")),
        Some(_) => return None,
    };
    let mut answer = Response::new(whole(content));
    let mut say = |name: HeaderName, value| answer.headers_mut().insert(name, HeaderValue::from_static(value));
    say(CONTENT_TYPE, kind);
    say(CONTENT_SECURITY_POLICY, POLICY);
    say(X_CONTENT_TYPE_OPTIONS, "nosniff");
    if kind == FONT {
        // Without it, every page is drawn in another font first.
        say(CACHE_CONTROL, "public, max-age=31536000");
    }
    Some(answer)
}
