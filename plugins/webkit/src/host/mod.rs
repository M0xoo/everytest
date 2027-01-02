//! The program that has the pages: WebKitGTK in a loop of its own, which does what it is asked to, one line of JSON each,
//! and tells what happens. What the inspector of WebKit can do is not done here.

mod events;
mod library;

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    ffi::{CStr, CString, c_char, c_int, c_uint, c_void},
    io::{self, BufRead, Write},
    path::PathBuf,
    ptr::{null, null_mut},
    thread,
    time::Instant,
};

use serde::{Deserialize, Serialize};

use self::library::{Callback, Library, Object, Text};
use crate::{WORLD, cookies::Cookie};

pub type Number = u64;

/// What libsoup numbers from nothing on.
const POLICIES: &[&str] = &["None", "Lax", "Strict"];

/// How the plugin asks.
#[derive(Serialize, Deserialize)]
#[serde(tag = "ask", rename_all = "snake_case")]
pub enum Ask {
    /// A context that keeps nothing. The one before is over.
    Begin {
        languages: Vec<String>,
        accepts_insecure: bool,
        downloads: Option<PathBuf>,
    },
    /// Where the files go that pages download; without it they get none.
    KeepDownloads {
        directory: Option<PathBuf>,
    },
    /// A page that no other opened.
    Open,
    /// Lets a page that another opened go where it wants to.
    GoOn {
        page: Number,
    },
    /// Goes through the history, and names the page if there is somewhere to go.
    Traverse {
        page: Number,
        delta: i64,
    },
    Load {
        page: Number,
        url: String,
        referrer: Option<String>,
    },
    /// Remembers the history of a page as it is now, for [`Ask::ForgetHistory`] to go back to.
    KeepHistory {
        page: Number,
    },
    ForgetHistory {
        page: Number,
    },
    /// Shows nothing behind the page, or white again.
    Background {
        page: Number,
        is_clear: bool,
    },
    /// Puts a finger on the page and takes it off again.
    Touch {
        page: Number,
        x: f64,
        y: f64,
    },
    /// Runs no scripts of the documents any more, but those of the inspector.
    StopScripts {
        page: Number,
    },
    Close {
        page: Number,
    },
    Resize {
        page: Number,
        width: i32,
        height: i32,
    },
    Focus {
        page: Number,
        is_in: bool,
    },
    Pointer {
        page: Number,
        does: Pointer,
        x: f64,
        y: f64,
        button: u32,
        state: u32,
        /// Whether a click begins that has nothing to do with the one before.
        is_new: bool,
    },
    Wheel {
        page: Number,
        x: f64,
        y: f64,
        delta_x: f64,
        delta_y: f64,
        state: u32,
    },
    Key {
        page: Number,
        is_down: bool,
        value: KeyValue,
        code: u16,
        state: u32,
    },
    AnswerDialog {
        page: Number,
        accept: bool,
        text: Option<String>,
    },
    ChooseFiles {
        page: Number,
        files: Option<Vec<String>>,
    },
    CancelDownload {
        download: Number,
    },
    SetOffline {
        is_offline: bool,
    },
    /// The name and password for servers that ask, or for those of `origin` alone.
    SignIn {
        username: String,
        password: String,
        origin: Option<String>,
    },
    SetPlace {
        latitude: f64,
        longitude: f64,
        accuracy: f64,
    },
    AddCookie {
        cookie: Cookie,
    },
    /// They are told later, as others know them.
    TellCookies,
    Grant {
        permissions: Vec<String>,
    },
    /// The answer tells that all before it was told.
    Nothing,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Pointer {
    Move,
    Press,
    Release,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeyValue {
    Character(char),
    /// As GDK calls it, such as `Return`.
    Named(String),
}

/// What the host says.
#[derive(Serialize, Deserialize)]
#[serde(tag = "say", rename_all = "snake_case")]
pub enum Say {
    Ready,
    /// It did what it was asked to. Answers come in the order of the questions.
    Done {
        page: Option<Number>,
    },
    Failed {
        why: String,
    },
    Opened {
        page: Number,
        opener: Number,
    },
    Closed {
        page: Number,
    },
    Crashed {
        page: Number,
    },
    Dialog {
        page: Number,
        kind: DialogKind,
        message: String,
        text: String,
    },
    WantsFiles {
        page: Number,
        takes_many: bool,
    },
    Called {
        page: Number,
        message: String,
    },
    /// A frame may go to another document, for which it has yet to ask.
    Deciding {
        page: Number,
    },
    LoadFailed {
        page: Number,
        why: String,
    },
    Download {
        download: Number,
        page: Number,
        url: String,
        name: String,
    },
    Cookies {
        cookies: Vec<Cookie>,
    },
    DownloadOver {
        download: Number,
        page: Number,
        is_whole: bool,
    },
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DialogKind {
    Alert,
    Confirm,
    Prompt,
    BeforeUnload,
}

struct Page {
    view: Object,
    scripts: Object,
    /// Whether it may go nowhere yet, and where it wants to.
    is_held: bool,
    decision: Object,
    dialog: Object,
    chooser: Object,
    /// The state of its history that [`Ask::ForgetHistory`] goes back to.
    history: Object,
}

struct Host {
    library: Library,
    began: Instant,
    /// How many milliseconds were left out, for clicks not to be taken for one double click.
    skipped: Cell<u32>,
    next: Cell<Number>,
    context: Cell<Object>,
    downloads_to: RefCell<Option<PathBuf>>,
    credentials: RefCell<Option<(CString, CString, Option<String>)>>,
    place: Cell<Option<(f64, f64, f64)>>,
    granted: RefCell<Vec<String>>,
    pages: RefCell<HashMap<Number, Page>>,
    /// With the page that asked for each.
    downloads: RefCell<HashMap<Number, (Object, Number)>>,
}

/// A line that waits for the loop, which is the only one that may touch what GTK has.
struct Asked {
    host: *const Host,
    line: String,
}

// SAFETY: the host lives as long as the process, and only the loop looks at it.
unsafe impl Send for Asked {}

fn say(what: &Say) {
    let mut out = io::stdout().lock();
    // When nobody listens the plugin is gone, and the end of its questions ends the host.
    let _ = serde_json::to_writer(&mut out, what)
        .map_err(io::Error::from)
        .and_then(|()| out.write_all(b"\n"))
        .and_then(|()| out.flush());
}

fn c(text: &str) -> CString {
    CString::new(text.replace('\0', "")).unwrap_or_default()
}

/// # Safety
/// `text` is null or a string with a null at its end.
unsafe fn read(text: Text) -> String {
    // SAFETY: as the caller says.
    if text.is_null() { String::new() } else { unsafe { CStr::from_ptr(text) }.to_string_lossy().into_owned() }
}

/// A list of strings as C wants it. It lives as long as what it is made of.
fn listed(all: &[CString]) -> Vec<Text> {
    all.iter().map(|one| one.as_ptr()).chain([null()]).collect()
}

/// Shows pages until nobody asks any more.
pub fn run(early: &str) -> Result<(), String> {
    let library = Library::load()?;
    // SAFETY: nothing of GTK was used before, and it takes no arguments.
    if unsafe { (library.gtk_init_check)(null_mut(), null_mut()) } == 0 {
        return Err("there is no display for WebKitGTK".into());
    }
    let host: &'static Host = Box::leak(Box::new(Host {
        library,
        began: Instant::now(),
        skipped: Cell::new(0),
        next: Cell::new(1),
        context: Cell::new(null_mut()),
        downloads_to: RefCell::default(),
        credentials: RefCell::default(),
        place: Cell::default(),
        granted: RefCell::default(),
        pages: RefCell::default(),
        downloads: RefCell::default(),
    }));
    EARLY.with(|known| known.replace(c(early)));
    // SAFETY: GTK is ready, and the host is never freed.
    unsafe {
        let library = &host.library;
        let kind = (library.soup_websocket_connection_get_type)();
        (library.g_type_class_ref)(kind);
        let message = (library.g_signal_lookup)(c"message".as_ptr(), kind);
        let host: *const Host = host;
        (library.g_signal_add_emission_hook)(message, 0, hears_message as Callback, host.cast_mut().cast(), null());
    }
    let (add, asks) = (host.library.g_idle_add, Asked { host, line: String::new() });
    thread::spawn(move || {
        let asks = asks;
        for line in io::stdin().lock().lines().map_while(Result::ok) {
            let asked = Box::into_raw(Box::new(Asked { host: asks.host, line }));
            // SAFETY: `asked` is taken back once, by the function that gets it. This one may be called from any thread.
            unsafe { add(answer as Callback, asked.cast()) };
        }
        // What WebKit does at an ordinary end waits for the thread of GTK.
        // SAFETY: nothing is left to be written.
        unsafe { libc::_exit(0) };
    });
    say(&Say::Ready);
    // SAFETY: GTK is ready, and this is the thread that made it so.
    unsafe { (host.library.gtk_main)() };
    Ok(())
}

thread_local! {
    /// What runs in our world before the scripts of a page do.
    static EARLY: RefCell<CString> = RefCell::default();
}

/// Lets the plugin send the inspector as much as it likes at once. Its server hangs up at more than 128 KB otherwise.
unsafe extern "C" fn hears_message(_: Object, _: c_uint, values: Object, host: Object) -> c_int {
    // SAFETY: the first value is the connection that the signal is of, and the optional function has this type where it exists.
    unsafe {
        let connection = (known(host).library.g_value_get_object)(values);
        (known(host).library.soup_websocket_connection_set_max_incoming_payload_size)(connection, 0);
        let whole = libc::dlsym(libc::RTLD_DEFAULT, c"soup_websocket_connection_set_max_total_message_size".as_ptr());
        if !whole.is_null() {
            std::mem::transmute::<Object, unsafe extern "C" fn(Object, u64)>(whole)(connection, 0);
        }
    }
    1
}

unsafe extern "C" fn answer(asked: Object) -> c_int {
    // SAFETY: made by `run` for this one call, and the host is never freed.
    let (host, line) = unsafe {
        let Asked { host, line } = *Box::from_raw(asked.cast::<Asked>());
        (&*host, line)
    };
    let answer = serde_json::from_str(&line).map_err(|error| error.to_string()).and_then(|ask| host.act(ask));
    say(&answer.map_or_else(|why| Say::Failed { why }, |page| Say::Done { page }));
    0
}

impl Host {
    fn number(&self) -> Number {
        self.next.replace(self.next.get() + 1)
    }

    fn view(&self, page: Number) -> Result<Object, String> {
        self.pages.borrow().get(&page).map(|page| page.view).ok_or_else(|| "the page is closed".into())
    }

    fn page_of(&self, view: Object) -> Option<Number> {
        self.pages.borrow().iter().find(|(_, page)| page.view == view).map(|(number, _)| *number)
    }

    fn act(&self, ask: Ask) -> Result<Option<Number>, String> {
        let library = &self.library;
        // SAFETY: this is the thread of GTK. Views are in `pages` until they are destroyed, and what was made here is given up once.
        unsafe {
            match ask {
                Ask::Begin { languages, accepts_insecure, downloads } => {
                    let known: Vec<_> = self.pages.borrow().keys().copied().collect();
                    known.into_iter().for_each(|page| self.close(page));
                    let before = self.context.replace((library.webkit_web_context_new_ephemeral)());
                    if !before.is_null() {
                        (library.g_object_unref)(before);
                    }
                    let context = self.context.get();
                    let languages: Vec<_> = languages.iter().map(|language| c(language)).collect();
                    (library.webkit_web_context_set_preferred_languages)(context, listed(&languages).as_ptr());
                    let data = (library.webkit_web_context_get_website_data_manager)(context);
                    (library.webkit_website_data_manager_set_tls_errors_policy)(data, c_int::from(!accepts_insecure));
                    self.connect(context, c"download-started", download_started as Callback, 0);
                    self.place.set(None);
                    let places = (library.webkit_web_context_get_geolocation_manager)(context);
                    self.connect(places, c"start", place_wanted as Callback, 0);
                    self.downloads_to.replace(downloads);
                    self.credentials.take();
                    self.granted.take();
                }
                Ask::Open => {
                    let page = self.open(null_mut());
                    // A page has no process before its first script or document, and what its inspector is told is lost.
                    (library.webkit_web_view_evaluate_javascript)(
                        self.view(page)?,
                        c"0".as_ptr(),
                        -1,
                        null(),
                        null(),
                        null_mut(),
                        null(),
                        null_mut(),
                    );
                    return Ok(Some(page));
                }
                Ask::GoOn { page } => {
                    let decision = self.pages.borrow_mut().get_mut(&page).map_or(null_mut(), |page| {
                        page.is_held = false;
                        std::mem::replace(&mut page.decision, null_mut())
                    });
                    if !decision.is_null() {
                        (library.webkit_policy_decision_use)(decision);
                        (library.g_object_unref)(decision);
                    }
                }
                Ask::Traverse { page, delta } => {
                    let view = self.view(page)?;
                    let list = (library.webkit_web_view_get_back_forward_list)(view);
                    let item =
                        (library.webkit_back_forward_list_get_nth_item)(list, c_int::try_from(delta).unwrap_or(c_int::MAX));
                    if item.is_null() {
                        return Ok(None);
                    }
                    (library.webkit_web_view_go_to_back_forward_list_item)(view, item);
                    return Ok(Some(page));
                }
                Ask::KeepDownloads { directory } => {
                    self.downloads_to.replace(directory);
                }
                Ask::Nothing => {}
                Ask::SetPlace { latitude, longitude, accuracy } => {
                    self.place.set(Some((latitude, longitude, accuracy)));
                    self.tell_place();
                }
                Ask::AddCookie { cookie } => {
                    let Cookie { name, value, domain, path, expires, http_only, secure, same_site } = cookie;
                    let (name, value, domain, path) = (c(&name), c(&value), c(&domain), c(&path));
                    let made = (library.soup_cookie_new)(name.as_ptr(), value.as_ptr(), domain.as_ptr(), path.as_ptr(), -1);
                    if expires >= 0 {
                        let date = (library.g_date_time_new_from_unix_utc)(expires);
                        (library.soup_cookie_set_expires)(made, date);
                        (library.g_date_time_unref)(date);
                    }
                    (library.soup_cookie_set_http_only)(made, http_only.into());
                    (library.soup_cookie_set_secure)(made, secure.into());
                    let policy = POLICIES.iter().position(|policy| *policy == same_site).unwrap_or(0);
                    (library.soup_cookie_set_same_site_policy)(made, c_int::try_from(policy).unwrap_or(0));
                    let jar = (library.webkit_web_context_get_cookie_manager)(self.context.get());
                    (library.webkit_cookie_manager_add_cookie)(jar, made, null_mut(), null(), null_mut());
                    (library.soup_cookie_free)(made);
                }
                Ask::TellCookies => {
                    let jar = (library.webkit_web_context_get_cookie_manager)(self.context.get());
                    let host = std::ptr::from_ref(self).cast_mut().cast();
                    (library.webkit_cookie_manager_get_all_cookies)(jar, null_mut(), cookies_told as Callback, host);
                }
                Ask::Load { page, url, referrer } => {
                    let view = self.view(page)?;
                    let request = (library.webkit_uri_request_new)(c(&url).as_ptr());
                    if let Some(referrer) = referrer {
                        let headers = (library.webkit_uri_request_get_http_headers)(request);
                        (library.soup_message_headers_replace)(headers, c"Referer".as_ptr(), c(&referrer).as_ptr());
                    }
                    (library.webkit_web_view_load_request)(view, request);
                    (library.g_object_unref)(request);
                }
                Ask::KeepHistory { page } => {
                    let state = (library.webkit_web_view_get_session_state)(self.view(page)?);
                    if let Some(page) = self.pages.borrow_mut().get_mut(&page) {
                        page.history = state;
                    }
                }
                Ask::ForgetHistory { page } => {
                    let view = self.view(page)?;
                    let state = self.pages.borrow().get(&page).map_or(null_mut(), |page| page.history);
                    if !state.is_null() {
                        (library.webkit_web_view_restore_session_state)(view, state);
                    }
                }
                Ask::StopScripts { page } => {
                    let settings = (library.webkit_web_view_get_settings)(self.view(page)?);
                    (library.webkit_settings_set_enable_javascript_markup)(settings, 0);
                }
                Ask::Close { page } => self.close(page),
                Ask::Resize { page, width, height } => {
                    let window = (library.gtk_widget_get_toplevel)(self.view(page)?);
                    // It never gets smaller than that.
                    (library.gtk_window_set_default_size)(window, width, height);
                    (library.gtk_window_resize)(window, width, height);
                }
                Ask::Focus { page, is_in } => {
                    let view = self.view(page)?;
                    (library.gtk_widget_grab_focus)(view);
                    let event = (library.gdk_event_new)(events::FOCUS);
                    let focus = event.cast::<events::Focus>();
                    (*focus).window = (library.g_object_ref)((library.gtk_widget_get_window)(view));
                    (*focus).is_in = is_in.into();
                    (library.gtk_widget_send_focus_change)(view, event);
                    (library.gdk_event_free)(event);
                }
                Ask::Pointer { page, does, x, y, button, state, is_new } => {
                    if is_new {
                        self.skipped.set(self.skipped.get() + 1000);
                    }
                    let view = self.view(page)?;
                    let kind = match does {
                        Pointer::Move => events::MOVE,
                        Pointer::Press => events::PRESS,
                        Pointer::Release => events::RELEASE,
                    };
                    self.send(view, kind, |event| {
                        if kind == events::MOVE {
                            let event = &mut *event.cast::<events::Motion>();
                            (event.x, event.y, event.x_root, event.y_root, event.state) = (x, y, x, y, state);
                        } else {
                            let event = &mut *event.cast::<events::Button>();
                            (event.x, event.y, event.x_root, event.y_root, event.state) = (x, y, x, y, state);
                            event.button = button;
                        }
                    });
                }
                Ask::Touch { page, x, y } => {
                    for kind in [events::TOUCH_BEGIN, events::TOUCH_END] {
                        self.send(self.view(page)?, kind, |event| {
                            let event = &mut *event.cast::<events::Touch>();
                            (event.x, event.y, event.x_root, event.y_root) = (x, y, x, y);
                            event.finger = std::ptr::without_provenance_mut(1);
                        });
                    }
                }
                Ask::Background { page, is_clear } => {
                    let shade = if is_clear { 0.0 } else { 1.0 };
                    (library.webkit_web_view_set_background_color)(self.view(page)?, [shade; 4].as_ptr());
                }
                Ask::Wheel { page, x, y, delta_x, delta_y, state } => {
                    let view = self.view(page)?;
                    let across = turns(delta_x, (library.gtk_widget_get_allocated_width)(view));
                    let down = turns(delta_y, (library.gtk_widget_get_allocated_height)(view));
                    self.send(view, events::WHEEL, |event| {
                        let event = &mut *event.cast::<events::Wheel>();
                        (event.x, event.y, event.x_root, event.y_root, event.state) = (x, y, x, y, state);
                        (event.direction, event.delta_x, event.delta_y) = (events::SMOOTH, across, down);
                    });
                }
                Ask::Key { page, is_down, value, code, state } => {
                    let value = match value {
                        KeyValue::Character(character) => (library.gdk_unicode_to_keyval)(character.into()),
                        KeyValue::Named(name) => (library.gdk_keyval_from_name)(c(&name).as_ptr()),
                    };
                    self.send(self.view(page)?, if is_down { events::KEY_DOWN } else { events::KEY_UP }, |event| {
                        let event = &mut *event.cast::<events::Key>();
                        (event.value, event.code, event.state) = (value, code, state);
                    });
                }
                Ask::AnswerDialog { page, accept, text } => {
                    let dialog = self
                        .pages
                        .borrow_mut()
                        .get_mut(&page)
                        .map_or(null_mut(), |page| std::mem::replace(&mut page.dialog, null_mut()));
                    if dialog.is_null() {
                        return Err("there is no dialog".into());
                    }
                    self.end_dialog(dialog, accept, text.as_deref());
                }
                Ask::ChooseFiles { page, files } => {
                    let chooser = self
                        .pages
                        .borrow_mut()
                        .get_mut(&page)
                        .map_or(null_mut(), |page| std::mem::replace(&mut page.chooser, null_mut()));
                    if chooser.is_null() {
                        return Err("no page asks for files".into());
                    }
                    if let Some(files) = files {
                        let files: Vec<_> = files.iter().map(|file| c(file)).collect();
                        (library.webkit_file_chooser_request_select_files)(chooser, listed(&files).as_ptr());
                    } else {
                        (library.webkit_file_chooser_request_cancel)(chooser);
                    }
                    (library.g_object_unref)(chooser);
                }
                Ask::CancelDownload { download } => {
                    let found = self.downloads.borrow().get(&download).copied();
                    if let Some((download, _)) = found {
                        (library.webkit_download_cancel)(download);
                    }
                }
                Ask::SetOffline { is_offline } => {
                    let data = (library.webkit_web_context_get_website_data_manager)(self.context.get());
                    if is_offline {
                        // Nobody listens at the port for discarding.
                        let nowhere = (library.webkit_network_proxy_settings_new)(c"http://127.0.0.1:9".as_ptr(), null());
                        (library.webkit_website_data_manager_set_network_proxy_settings)(data, 2, nowhere);
                        (library.webkit_network_proxy_settings_free)(nowhere);
                    } else {
                        (library.webkit_website_data_manager_set_network_proxy_settings)(data, 0, null_mut());
                    }
                }
                Ask::SignIn { username, password, origin } => {
                    self.credentials.replace((!username.is_empty()).then_some((c(&username), c(&password), origin)));
                }
                Ask::Grant { permissions } => {
                    self.granted.replace(permissions);
                }
            }
        }
        Ok(None)
    }

    /// # Safety
    /// On the thread of GTK, with an object that has this signal and a function of its type.
    unsafe fn connect(&self, object: Object, signal: &CStr, does: Callback, flags: u32) {
        let host = std::ptr::from_ref(self).cast_mut().cast();
        // SAFETY: as the caller says, and the host is never freed.
        unsafe { (self.library.g_signal_connect_data)(object, signal.as_ptr(), does, host, null(), flags) };
    }

    /// # Safety
    /// On the thread of GTK, with a view that is shown.
    unsafe fn send(&self, view: Object, kind: c_int, fill: impl FnOnce(Object)) {
        let library = &self.library;
        // SAFETY: events are made as large as the largest of them, and all but that of the focus begin with `Any`.
        unsafe {
            let event = (library.gdk_event_new)(kind);
            let seat = (library.gdk_display_get_default_seat)((library.gdk_display_get_default)());
            let is_key = kind == events::KEY_DOWN || kind == events::KEY_UP;
            (library.gdk_event_set_device)(
                event,
                if is_key { (library.gdk_seat_get_keyboard)(seat) } else { (library.gdk_seat_get_pointer)(seat) },
            );
            let any = event.cast::<events::Any>();
            (*any).window = (library.g_object_ref)((library.gtk_widget_get_window)(view));
            (*any).time = u32::try_from(self.began.elapsed().as_millis()).unwrap_or(u32::MAX).saturating_add(self.skipped.get());
            fill(event);
            (library.gtk_widget_event)(view, event);
            (library.gdk_event_free)(event);
        }
    }

    /// # Safety
    /// On the thread of GTK, with null or the view of the page that opens this one.
    unsafe fn open(&self, opener: Object) -> Number {
        let library = &self.library;
        // SAFETY: the types of the properties are those of the values, and a null ends them.
        unsafe {
            let scripts = (library.webkit_user_content_manager_new)();
            let world = c(WORLD);
            self.connect(scripts, c"script-message-received::everytest", called as Callback, 0);
            (library.webkit_user_content_manager_register_script_message_handler_in_world)(
                scripts,
                c"everytest".as_ptr(),
                world.as_ptr(),
            );
            let early = EARLY.with(|early| {
                (library.webkit_user_script_new_for_world)(early.borrow().as_ptr(), 0, 0, world.as_ptr(), null(), null())
            });
            (library.webkit_user_content_manager_add_script)(scripts, early);
            (library.webkit_user_script_unref)(early);
            let kind = (library.webkit_web_view_get_type)();
            let (from, source) = if opener.is_null() { (c"web-context", self.context.get()) } else { (c"related-view", opener) };
            let view =
                (library.g_object_new)(kind, c"user-content-manager".as_ptr(), scripts, from.as_ptr(), source, null::<c_char>());
            (library.g_object_unref)(scripts);
            // It clicks for every touch before the page can say that it handled it.
            let taps = (library.g_object_get_data)(view, c"wk-view-multi-press-gesture".as_ptr());
            if !taps.is_null() {
                (library.gtk_event_controller_set_propagation_phase)(taps, 0);
            }
            let settings = (library.webkit_web_view_get_settings)(view);
            (library.webkit_settings_set_enable_developer_extras)(settings, 1);
            // The inspector does not tell when a document comes back from there.
            (library.webkit_settings_set_enable_page_cache)(settings, 0);
            for (signal, does) in [
                (c"create", create as Callback),
                (c"close", closed as Callback),
                (c"script-dialog", dialog as Callback),
                (c"run-file-chooser", wants_files as Callback),
                (c"permission-request", wants_permission as Callback),
                (c"authenticate", wants_password as Callback),
                (c"web-process-terminated", crashed as Callback),
                (c"decide-policy", decides as Callback),
                (c"load-failed", load_failed as Callback),
                (c"context-menu", no_menu as Callback),
            ] {
                self.connect(view, signal, does, 0);
            }
            let window = (library.gtk_offscreen_window_new)();
            (library.gtk_window_set_default_size)(window, 1280, 720);
            (library.gtk_container_add)(window, view);
            (library.gtk_widget_show_all)(window);
            let number = self.number();
            self.pages.borrow_mut().insert(
                number,
                Page {
                    view,
                    scripts,
                    is_held: !opener.is_null(),
                    decision: null_mut(),
                    dialog: null_mut(),
                    chooser: null_mut(),
                    history: null_mut(),
                },
            );
            number
        }
    }

    fn tell_place(&self) {
        let Some((latitude, longitude, accuracy)) = self.place.get() else { return };
        let library = &self.library;
        // SAFETY: on the thread of GTK, as all of this, and the context lives until the next one begins.
        unsafe {
            let places = (library.webkit_web_context_get_geolocation_manager)(self.context.get());
            let place = (library.webkit_geolocation_position_new)(latitude, longitude, accuracy);
            (library.webkit_geolocation_manager_update_position)(places, place);
            (library.webkit_geolocation_position_free)(place);
        }
    }

    fn close(&self, page: Number) {
        let Some(Page { view, decision, dialog, chooser, history, .. }) = self.pages.borrow_mut().remove(&page) else { return };
        // SAFETY: the view was in `pages`, so it is not destroyed yet.
        unsafe {
            if !dialog.is_null() {
                self.end_dialog(dialog, false, None);
            }
            for left in [decision, chooser].into_iter().filter(|left| !left.is_null()) {
                (self.library.g_object_unref)(left);
            }
            if !history.is_null() {
                (self.library.webkit_web_view_session_state_unref)(history);
            }
            (self.library.gtk_widget_destroy)((self.library.gtk_widget_get_toplevel)(view));
        }
    }

    /// # Safety
    /// On the thread of GTK, with a dialog that is ours and that nobody uses afterwards.
    unsafe fn end_dialog(&self, dialog: Object, accept: bool, text: Option<&str>) {
        let library = &self.library;
        // SAFETY: as the caller says; each kind is answered by the function for it.
        unsafe {
            match (library.webkit_script_dialog_get_dialog_type)(dialog) {
                1 | 3 => (library.webkit_script_dialog_confirm_set_confirmed)(dialog, accept.into()),
                2 if accept => (library.webkit_script_dialog_prompt_set_text)(dialog, c(text.unwrap_or_default()).as_ptr()),
                _ => {}
            }
            (library.webkit_script_dialog_close)(dialog);
            (library.webkit_script_dialog_unref)(dialog);
        }
    }
}

/// # Safety
/// `host` is what [`Host::connect`] gave.
unsafe fn known(host: Object) -> &'static Host {
    // SAFETY: as the caller says, and the host is never freed.
    unsafe { &*host.cast::<Host>() }
}

// What WebKit calls. SAFETY of all: the arguments are those of the signal, and `host` is ours.

unsafe extern "C" fn called(scripts: Object, result: Object, host: Object) {
    // SAFETY: see above; the string is ours to free.
    unsafe {
        let host = known(host);
        let library = &host.library;
        let text = (library.jsc_value_to_string)((library.webkit_javascript_result_get_js_value)(result));
        let page = host.pages.borrow().iter().find(|(_, page)| page.scripts == scripts).map(|(number, _)| *number);
        if let Some(page) = page {
            say(&Say::Called { page, message: read(text) });
        }
        (library.g_free)(text.cast());
    }
}

unsafe extern "C" fn create(opener: Object, _: Object, host: Object) -> Object {
    // SAFETY: see above.
    unsafe {
        let host = known(host);
        let Some(number) = host.page_of(opener) else { return null_mut() };
        let page = host.open(opener);
        say(&Say::Opened { page, opener: number });
        host.view(page).unwrap_or(null_mut())
    }
}

unsafe extern "C" fn closed(view: Object, host: Object) {
    // SAFETY: see above.
    let host = unsafe { known(host) };
    if let Some(page) = host.page_of(view) {
        host.close(page);
        say(&Say::Closed { page });
    }
}

unsafe extern "C" fn crashed(view: Object, _: c_int, host: Object) {
    // SAFETY: see above.
    if let Some(page) = unsafe { known(host) }.page_of(view) {
        say(&Say::Crashed { page });
    }
}

unsafe extern "C" fn decides(view: Object, decision: Object, kind: c_int, host: Object) -> c_int {
    const RESPONSE: c_int = 2;
    // SAFETY: see above; only an answer has the function that is asked of one.
    unsafe {
        let host = known(host);
        let library = &host.library;
        if kind == RESPONSE {
            if (library.webkit_response_policy_decision_is_mime_type_supported)(decision) == 0 {
                (library.webkit_policy_decision_download)(decision);
                return 1;
            }
            return 0;
        }
        let Some(number) = host.page_of(view) else { return 0 };
        if kind == 0 && host.opens_another(decision) {
            return 1;
        }
        if let Some(page) = host.pages.borrow_mut().get_mut(&number)
            && page.is_held
            && page.decision.is_null()
        {
            page.decision = (library.g_object_ref)(decision);
            return 1;
        }
        say(&Say::Deciding { page: number });
        0
    }
}

impl Host {
    /// Opens what a person asks for in a tab or a window of its own, which a view leaves to the program around it.
    unsafe fn opens_another(&self, decision: Object) -> bool {
        const MIDDLE: c_uint = 2;
        const SHIFT_OR_CONTROL: c_uint = 1 | 4;
        let library = &self.library;
        // SAFETY: on the thread of GTK, with the decision about a navigation.
        unsafe {
            let action = (library.webkit_navigation_policy_decision_get_navigation_action)(decision);
            let is_link = (library.webkit_navigation_action_get_navigation_type)(action) == 0;
            let is_apart = (library.webkit_navigation_action_get_mouse_button)(action) == MIDDLE
                || (library.webkit_navigation_action_get_modifiers)(action) & SHIFT_OR_CONTROL != 0;
            if !is_link || !is_apart {
                return false;
            }
            let number = self.open(null_mut());
            let view = self.pages.borrow_mut().get_mut(&number).map(|page| {
                page.is_held = true;
                page.view
            });
            (library.webkit_policy_decision_ignore)(decision);
            if let Some(view) = view {
                (library.webkit_web_view_load_request)(view, (library.webkit_navigation_action_get_request)(action));
            }
            say(&Say::Opened { page: number, opener: 0 });
            true
        }
    }
}

unsafe extern "C" fn load_failed(view: Object, _: c_int, _: Text, error: *const events::Failure, host: Object) -> c_int {
    // SAFETY: see above.
    unsafe {
        // Another one took its place.
        const CANCELLED: c_int = 302;
        if (*error).code != CANCELLED
            && let Some(page) = known(host).page_of(view)
        {
            say(&Say::LoadFailed { page, why: read((*error).message) });
        }
        1
    }
}

unsafe extern "C" fn no_menu(_: Object, _: Object, _: Object, _: Object, _: Object) -> c_int {
    1
}

unsafe extern "C" fn dialog(view: Object, dialog: Object, host: Object) -> c_int {
    // SAFETY: see above.
    unsafe {
        let host = known(host);
        let library = &host.library;
        let Some(page) = host.page_of(view) else { return 0 };
        let kind = match (library.webkit_script_dialog_get_dialog_type)(dialog) {
            0 => DialogKind::Alert,
            1 => DialogKind::Confirm,
            2 => DialogKind::Prompt,
            _ => DialogKind::BeforeUnload,
        };
        let text = match kind {
            DialogKind::Prompt => read((library.webkit_script_dialog_prompt_get_default_text)(dialog)),
            _ => String::new(),
        };
        let message = read((library.webkit_script_dialog_get_message)(dialog));
        if let Some(page) = host.pages.borrow_mut().get_mut(&page) {
            page.dialog = (library.webkit_script_dialog_ref)(dialog);
        }
        say(&Say::Dialog { page, kind, message, text });
        1
    }
}

unsafe extern "C" fn wants_files(view: Object, request: Object, host: Object) -> c_int {
    // SAFETY: see above.
    unsafe {
        let host = known(host);
        let Some(page) = host.page_of(view) else { return 0 };
        if let Some(page) = host.pages.borrow_mut().get_mut(&page) {
            let before = std::mem::replace(&mut page.chooser, (host.library.g_object_ref)(request));
            if !before.is_null() {
                (host.library.webkit_file_chooser_request_cancel)(before);
                (host.library.g_object_unref)(before);
            }
        }
        say(&Say::WantsFiles { page, takes_many: (host.library.webkit_file_chooser_request_get_select_multiple)(request) != 0 });
        1
    }
}

unsafe extern "C" fn wants_permission(_: Object, request: Object, host: Object) -> c_int {
    // SAFETY: see above.
    unsafe {
        let host = known(host);
        let kind = read((host.library.g_type_name_from_instance)(request));
        let name = match &*kind {
            "WebKitGeolocationPermissionRequest" => "geolocation",
            "WebKitNotificationPermissionRequest" => "notifications",
            "WebKitClipboardPermissionRequest" => "clipboard-read",
            _ => "",
        };
        if host.granted.borrow().iter().any(|granted| granted == name) {
            (host.library.webkit_permission_request_allow)(request);
        } else {
            (host.library.webkit_permission_request_deny)(request);
        }
        1
    }
}

unsafe extern "C" fn wants_password(_: Object, request: Object, host: Object) -> c_int {
    // SAFETY: see above.
    unsafe {
        let host = known(host);
        let library = &host.library;
        let is_wrong = (library.webkit_authentication_request_is_retry)(request) != 0;
        let credentials = host.credentials.borrow();
        let origin = (library.webkit_authentication_request_get_security_origin)(request);
        let asks = (library.webkit_security_origin_to_string)(origin);
        let is_meant = |known: &&(CString, CString, Option<String>)| {
            let of = known.2.as_deref().map(|of| of.trim_end_matches('/').to_lowercase());
            !is_wrong && of.is_none_or(|of| of == read(asks))
        };
        let known = credentials.as_ref().filter(is_meant);
        (library.g_free)(asks.cast_mut().cast());
        (library.webkit_security_origin_unref)(origin);
        let Some((username, password, _)) = known else {
            // Without any, the page gets the answer that asked for them.
            (library.webkit_authentication_request_authenticate)(request, null_mut());
            return 1;
        };
        let credential = (library.webkit_credential_new)(username.as_ptr(), password.as_ptr(), 0);
        (library.webkit_authentication_request_authenticate)(request, credential);
        (library.webkit_credential_free)(credential);
        1
    }
}

unsafe extern "C" fn place_wanted(_: Object, host: Object) -> c_int {
    // SAFETY: see above.
    unsafe { known(host) }.tell_place();
    1
}

unsafe extern "C" fn cookies_told(jar: Object, result: Object, host: Object) {
    // SAFETY: see above; the list and what is in it are ours to free.
    unsafe {
        let library = &known(host).library;
        let list = (library.webkit_cookie_manager_get_all_cookies_finish)(jar, result, null_mut());
        let mut cookies = Vec::new();
        let mut link = list;
        while !link.is_null() {
            let cookie = (*link).data;
            let expires = (library.soup_cookie_get_expires)(cookie);
            let policy = usize::try_from((library.soup_cookie_get_same_site_policy)(cookie)).unwrap_or(0);
            cookies.push(Cookie {
                name: read((library.soup_cookie_get_name)(cookie)),
                value: read((library.soup_cookie_get_value)(cookie)),
                domain: read((library.soup_cookie_get_domain)(cookie)),
                path: read((library.soup_cookie_get_path)(cookie)),
                expires: if expires.is_null() { -1 } else { (library.g_date_time_to_unix)(expires) },
                http_only: (library.soup_cookie_get_http_only)(cookie) != 0,
                secure: (library.soup_cookie_get_secure)(cookie) != 0,
                same_site: (*POLICIES.get(policy).unwrap_or(&"None")).to_owned(),
            });
            (library.soup_cookie_free)(cookie);
            link = (*link).next;
        }
        (library.g_list_free)(list);
        say(&Say::Cookies { cookies });
    }
}

/// How many turns of the wheel move a view of this size so many pixels: WebKit goes further with one the larger it is.
fn turns(pixels: f64, size: c_int) -> f64 {
    pixels / f64::from(size.max(1)).powf(2.0 / 3.0).floor()
}

unsafe extern "C" fn download_started(_: Object, download: Object, host: Object) {
    // SAFETY: see above; the download is ours until it is over.
    unsafe {
        let host = known(host);
        // A page that is only there for the download may be gone by now.
        let page = host.page_of((host.library.webkit_download_get_web_view)(download)).unwrap_or(0);
        host.downloads.borrow_mut().insert(host.number(), ((host.library.g_object_ref)(download), page));
        host.connect(download, c"decide-destination", named as Callback, 0);
        host.connect(download, c"failed", failed as Callback, 0);
        host.connect(download, c"finished", finished as Callback, 0);
    }
}

impl Host {
    /// The number of a download, and its page.
    fn number_of(&self, download: Object) -> Option<(Number, Number)> {
        self.downloads.borrow().iter().find(|(_, (known, _))| *known == download).map(|(number, (_, page))| (*number, *page))
    }

    fn end_download(&self, download: Object, is_whole: bool) {
        let Some((number, page)) = self.number_of(download) else { return };
        self.downloads.borrow_mut().remove(&number);
        say(&Say::DownloadOver { download: number, page, is_whole });
        // SAFETY: `download_started` took hold of it, and it is in no list any more.
        unsafe { (self.library.g_object_unref)(download) };
    }
}

unsafe extern "C" fn named(download: Object, name: Text, host: Object) -> c_int {
    // SAFETY: see above.
    unsafe {
        let host = known(host);
        let library = &host.library;
        let Some((number, page)) = host.number_of(download) else { return 0 };
        let url = read((library.webkit_uri_request_get_uri)((library.webkit_download_get_request)(download)));
        say(&Say::Download { download: number, page, url, name: read(name) });
        match &*host.downloads_to.borrow() {
            Some(directory) => {
                let to = format!("file://{}", directory.join(number.to_string()).display());
                (library.webkit_download_set_destination)(download, c(&to).as_ptr());
            }
            None => (library.webkit_download_cancel)(download),
        }
        1
    }
}

unsafe extern "C" fn failed(download: Object, _: *const c_void, host: Object) {
    // SAFETY: see above.
    unsafe { known(host) }.end_download(download, false);
}

unsafe extern "C" fn finished(download: Object, host: Object) {
    // SAFETY: see above.
    unsafe { known(host) }.end_download(download, true);
}
