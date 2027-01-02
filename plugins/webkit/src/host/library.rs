//! What we call of WebKitGTK and of what it stands on. Found when the program runs, so that nobody needs it to build EveryTest.

use std::ffi::{CStr, c_char, c_double, c_int, c_uint, c_ulong, c_void};

use super::events::List;

pub type Object = *mut c_void;
pub type Text = *const c_char;
pub type Callback = *const c_void;

/// What the package is called that has the library.
pub const PACKAGE: &str = "libwebkit2gtk-4.1-0";

macro_rules! library {
    ($(fn $name:ident($($given:ty),* $(,)?) $(-> $answer:ty)?;)*) => {
        #[allow(non_snake_case)]
        pub struct Library {
            $(pub $name: unsafe extern "C" fn($($given),*) $(-> $answer)?,)*
            /// Makes an object of a type, from the names and values of its properties and a null.
            pub g_object_new: unsafe extern "C" fn(c_ulong, Text, ...) -> Object,
        }

        impl Library {
            pub fn load() -> Result<Self, String> {
                // SAFETY: the name is a string with a null at its end.
                let library = unsafe { libc::dlopen(c"libwebkit2gtk-4.1.so.0".as_ptr(), libc::RTLD_NOW | libc::RTLD_GLOBAL) };
                if library.is_null() {
                    return Err(format!("WebKitGTK is not installed. On Debian and Ubuntu its package is {PACKAGE}"));
                }
                let find = |name: &CStr| {
                    // SAFETY: the library is open and stays so.
                    let found = unsafe { libc::dlsym(library, name.as_ptr()) };
                    if found.is_null() { Err(format!("this WebKitGTK is too old: it has no {}", name.to_string_lossy())) } else { Ok(found) }
                };
                Ok(Self {
                    $($name: {
                        let found = find(const {
                            match CStr::from_bytes_with_nul(concat!(stringify!($name), "\0").as_bytes()) { Ok(name) => name, Err(_) => panic!() }
                        })?;
                        // SAFETY: the function of this name has this type, as the headers of the library say.
                        unsafe { std::mem::transmute::<*mut c_void, unsafe extern "C" fn($($given),*) $(-> $answer)?>(found) }
                    },)*
                    // SAFETY: as above.
                    g_object_new: unsafe {
                        std::mem::transmute::<*mut c_void, unsafe extern "C" fn(c_ulong, Text, ...) -> Object>(find(c"g_object_new")?)
                    },
                })
            }
        }
    };
}

library! {
    fn gtk_init_check(*mut c_int, *mut *mut *mut c_char) -> c_int;
    fn gtk_main();
    fn g_idle_add(Callback, Object) -> c_uint;
    fn g_free(Object);
    fn g_object_ref(Object) -> Object;
    fn g_object_get_data(Object, Text) -> Object;
    fn gtk_event_controller_set_propagation_phase(Object, c_int);
    fn g_object_unref(Object);
    fn g_type_class_ref(c_ulong) -> Object;
    fn g_signal_lookup(Text, c_ulong) -> c_uint;
    fn g_signal_add_emission_hook(c_uint, c_uint, Callback, Object, Callback) -> c_ulong;
    fn g_value_get_object(Object) -> Object;
    fn soup_websocket_connection_get_type() -> c_ulong;
    fn soup_websocket_connection_set_max_incoming_payload_size(Object, u64);
    fn g_signal_connect_data(Object, Text, Callback, Object, Callback, c_uint) -> c_ulong;
    fn g_type_name_from_instance(Object) -> Text;

    fn gtk_offscreen_window_new() -> Object;
    fn gtk_container_add(Object, Object);
    fn gtk_window_set_default_size(Object, c_int, c_int);
    fn gtk_window_resize(Object, c_int, c_int);
    fn gtk_widget_show_all(Object);
    fn gtk_widget_destroy(Object);
    fn gtk_widget_get_toplevel(Object) -> Object;
    fn gtk_widget_get_window(Object) -> Object;
    fn gtk_widget_grab_focus(Object);
    fn gtk_widget_event(Object, Object) -> c_int;
    fn gtk_widget_send_focus_change(Object, Object) -> c_int;
    fn gdk_event_new(c_int) -> Object;
    fn gdk_event_free(Object);
    fn gdk_event_set_device(Object, Object);
    fn gdk_display_get_default() -> Object;
    fn gdk_display_get_default_seat(Object) -> Object;
    fn gdk_seat_get_pointer(Object) -> Object;
    fn gdk_seat_get_keyboard(Object) -> Object;
    fn gdk_unicode_to_keyval(c_uint) -> c_uint;
    fn gdk_keyval_from_name(Text) -> c_uint;

    fn webkit_web_context_new_ephemeral() -> Object;
    fn webkit_web_context_set_preferred_languages(Object, *const Text);
    fn webkit_web_context_get_website_data_manager(Object) -> Object;
    fn webkit_website_data_manager_set_tls_errors_policy(Object, c_int);
    fn webkit_website_data_manager_set_network_proxy_settings(Object, c_int, Object);
    fn webkit_network_proxy_settings_new(Text, *const Text) -> Object;
    fn webkit_network_proxy_settings_free(Object);

    fn webkit_user_content_manager_new() -> Object;
    fn webkit_user_content_manager_add_script(Object, Object);
    fn webkit_user_content_manager_register_script_message_handler_in_world(Object, Text, Text) -> c_int;
    fn webkit_user_script_new_for_world(Text, c_int, c_int, Text, *const Text, *const Text) -> Object;
    fn webkit_user_script_unref(Object);
    fn webkit_javascript_result_get_js_value(Object) -> Object;
    fn jsc_value_to_string(Object) -> *mut c_char;

    fn webkit_web_view_get_type() -> c_ulong;
    fn webkit_web_view_get_settings(Object) -> Object;
    fn webkit_web_view_set_background_color(Object, *const c_double);
    fn webkit_settings_set_enable_developer_extras(Object, c_int);
    fn webkit_settings_set_enable_page_cache(Object, c_int);
    fn gtk_widget_get_allocated_width(Object) -> c_int;
    fn gtk_widget_get_allocated_height(Object) -> c_int;
    fn webkit_web_view_get_back_forward_list(Object) -> Object;
    fn webkit_web_view_go_to_back_forward_list_item(Object, Object);
    fn webkit_back_forward_list_get_nth_item(Object, c_int) -> Object;
    fn webkit_policy_decision_use(Object);
    fn webkit_policy_decision_ignore(Object);
    fn webkit_navigation_policy_decision_get_navigation_action(Object) -> Object;
    fn webkit_navigation_action_get_navigation_type(Object) -> c_int;
    fn webkit_navigation_action_get_mouse_button(Object) -> c_uint;
    fn webkit_navigation_action_get_modifiers(Object) -> c_uint;
    fn webkit_navigation_action_get_request(Object) -> Object;
    fn webkit_uri_request_new(Text) -> Object;
    fn webkit_uri_request_get_http_headers(Object) -> Object;
    fn soup_message_headers_replace(Object, Text, Text);
    fn webkit_web_view_load_request(Object, Object);
    fn webkit_web_view_get_session_state(Object) -> Object;
    fn webkit_web_view_restore_session_state(Object, Object);
    fn webkit_web_view_session_state_unref(Object);
    fn webkit_settings_set_enable_javascript_markup(Object, c_int);
    fn webkit_policy_decision_download(Object);
    fn webkit_response_policy_decision_is_mime_type_supported(Object) -> c_int;
    fn webkit_web_context_get_geolocation_manager(Object) -> Object;
    fn webkit_geolocation_position_new(c_double, c_double, c_double) -> Object;
    fn webkit_geolocation_position_free(Object);
    fn webkit_geolocation_manager_update_position(Object, Object);
    fn webkit_authentication_request_get_security_origin(Object) -> Object;
    fn webkit_security_origin_to_string(Object) -> Text;
    fn webkit_security_origin_unref(Object);
    fn webkit_web_context_get_cookie_manager(Object) -> Object;
    fn webkit_cookie_manager_add_cookie(Object, Object, Object, *const c_void, Object);
    fn webkit_cookie_manager_get_all_cookies(Object, Object, Callback, Object);
    fn webkit_cookie_manager_get_all_cookies_finish(Object, Object, Object) -> *mut List;
    fn soup_cookie_new(Text, Text, Text, Text, c_int) -> Object;
    fn soup_cookie_free(Object);
    fn soup_cookie_get_name(Object) -> Text;
    fn soup_cookie_get_value(Object) -> Text;
    fn soup_cookie_get_domain(Object) -> Text;
    fn soup_cookie_get_path(Object) -> Text;
    fn soup_cookie_get_expires(Object) -> Object;
    fn soup_cookie_set_expires(Object, Object);
    fn soup_cookie_get_http_only(Object) -> c_int;
    fn soup_cookie_set_http_only(Object, c_int);
    fn soup_cookie_get_secure(Object) -> c_int;
    fn soup_cookie_set_secure(Object, c_int);
    fn soup_cookie_get_same_site_policy(Object) -> c_int;
    fn soup_cookie_set_same_site_policy(Object, c_int);
    fn g_date_time_new_from_unix_utc(i64) -> Object;
    fn g_date_time_to_unix(Object) -> i64;
    fn g_date_time_unref(Object);
    fn g_list_free(*mut List);
    fn webkit_web_view_evaluate_javascript(Object, Text, isize, Text, Text, Object, *const c_void, Object);

    fn webkit_script_dialog_ref(Object) -> Object;
    fn webkit_script_dialog_unref(Object);
    fn webkit_script_dialog_close(Object);
    fn webkit_script_dialog_get_dialog_type(Object) -> c_int;
    fn webkit_script_dialog_get_message(Object) -> Text;
    fn webkit_script_dialog_confirm_set_confirmed(Object, c_int);
    fn webkit_script_dialog_prompt_get_default_text(Object) -> Text;
    fn webkit_script_dialog_prompt_set_text(Object, Text);

    fn webkit_file_chooser_request_get_select_multiple(Object) -> c_int;
    fn webkit_file_chooser_request_select_files(Object, *const Text);
    fn webkit_file_chooser_request_cancel(Object);

    fn webkit_permission_request_allow(Object);
    fn webkit_permission_request_deny(Object);

    fn webkit_download_get_web_view(Object) -> Object;
    fn webkit_download_get_request(Object) -> Object;
    fn webkit_download_set_destination(Object, Text);
    fn webkit_download_cancel(Object);
    fn webkit_uri_request_get_uri(Object) -> Text;

    fn webkit_authentication_request_is_retry(Object) -> c_int;
    fn webkit_authentication_request_authenticate(Object, Object);
    fn webkit_credential_new(Text, Text, c_int) -> Object;
    fn webkit_credential_free(Object);
}
