//! Read-only Net2 preview. Records and images live here, outside the design.
use std::{cell::RefCell, rc::Rc};

use serde_json::Value;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::spawn_local;
use web_sys::{HtmlButtonElement, HtmlSelectElement};

use crate::{
    card_design::{MAX_IMAGE_BYTES, PreviewImage},
    client::{element, on_click},
    designer_client::draw_preview,
    net2::{User, field, read_user, read_users, text},
    net2_client::{call, fill, user_image},
    reader::State,
};

pub struct Person {
    pub user: User,
    pub position: String,
    pub personnel: String,
    pub portrait: Option<PreviewImage>,
}

#[derive(Default)]
struct LivePreview {
    enabled: bool,
    login: Option<Rc<()>>,
    request: u64,
    person: Option<Rc<Person>>,
}

thread_local! {
    static LIVE: RefCell<LivePreview> = RefCell::new(LivePreview::default());
}

pub fn current() -> (bool, Option<Rc<Person>>) {
    LIVE.with_borrow(|live| (live.enabled, live.person.clone()))
}

fn person_picker() -> HtmlSelectElement {
    element("designer-live-person").unchecked_into()
}

fn status(message: &str) {
    element("designer-live-status").set_text_content(Some(message));
}

fn reset_picker(connected: bool) {
    person_picker().set_value("");
    fill("designer-live-person", &[]);
    person_picker().set_disabled(true);
    element("designer-live-load")
        .unchecked_into::<HtmlButtonElement>()
        .set_disabled(false);
    element("designer-live-sign-in").set_hidden(connected);
    element("designer-live-controls").set_hidden(!connected);
    status("");
}

pub fn render_connection(state: &State) {
    let login = state.net2.as_ref().map(|session| session.login.clone());
    let reset = LIVE.with_borrow_mut(|live| {
        let same = match (&live.login, &login) {
            (Some(old), Some(new)) => Rc::ptr_eq(old, new),
            (None, None) => true,
            _ => false,
        };
        if same {
            return false;
        }
        live.login = login;
        live.request += 1;
        live.person = None;
        true
    });
    if reset {
        reset_picker(state.net2.is_some());
        if current().0 {
            draw_preview();
        }
    }
}

fn begin() -> Option<u64> {
    LIVE.with_borrow_mut(|live| {
        if !live.enabled || live.login.is_none() {
            return None;
        }
        live.request += 1;
        live.person = None;
        Some(live.request)
    })
}

fn current_request(request: u64) -> bool {
    LIVE.with_borrow(|live| live.request == request)
}

async fn load_people(state: Rc<RefCell<State>>, request: u64) {
    let result = call(&state, "GET", "/users", None)
        .await
        .map_err(|problem| problem.message)
        .and_then(|body| read_users(&body));
    if !current_request(request) {
        return;
    }
    element("designer-live-load")
        .unchecked_into::<HtmlButtonElement>()
        .set_disabled(false);
    match result {
        Ok(users) => {
            let mut choices: Vec<_> = users
                .into_iter()
                .map(|user| (user.id, format!("{} · #{}", user.name(), user.id)))
                .collect();
            choices.sort_by_cached_key(|(_, name)| name.to_lowercase());
            fill("designer-live-person", &choices);
            person_picker().set_disabled(choices.is_empty());
            status(if choices.is_empty() {
                "Net2 returned no people."
            } else {
                ""
            });
        }
        Err(error) => status(&error),
    }
}

fn live_person(body: &str, id: i32) -> Result<Person, String> {
    let user = read_user(body, id)?;
    let profile: Value = serde_json::from_str(body).unwrap();
    let custom = |id: i64| {
        field(&profile, "customFields")
            .and_then(Value::as_array)
            .and_then(|fields| {
                fields
                    .iter()
                    .find(|entry| field(entry, "id").and_then(Value::as_i64) == Some(id))
            })
            .map(|entry| text(entry, "value"))
            .unwrap_or_default()
    };
    Ok(Person {
        user,
        position: custom(10),
        personnel: custom(14),
        portrait: None,
    })
}

async fn preview_person(state: Rc<RefCell<State>>, request: u64, id: i32) {
    let result = call(&state, "GET", &format!("/users/{id}"), None)
        .await
        .map_err(|problem| problem.message)
        .and_then(|body| live_person(&body, id));
    if !current_request(request) {
        return;
    }
    let mut person = match result {
        Ok(person) => person,
        Err(error) => {
            status(&error);
            return;
        }
    };
    let mut message = if person.user.has_image {
        ""
    } else {
        "This person has no Net2 photo."
    };
    if person.user.has_image {
        status("Loading photo…");
        person.portrait = user_image(&state, id)
            .await
            .ok()
            .filter(|data| data.length() as usize <= MAX_IMAGE_BYTES)
            .and_then(|data| PreviewImage::new(&data).ok());
        if person.portrait.is_none() {
            message = "The person loaded, but their photo could not be shown.";
        }
    }
    if current_request(request) {
        LIVE.with_borrow_mut(|live| live.person = Some(Rc::new(person)));
        status(message);
        draw_preview();
    }
}

fn change(id: &str, f: impl FnMut() + 'static) {
    let listener = Closure::<dyn FnMut()>::new(f);
    element(id).set_onchange(Some(listener.as_ref().unchecked_ref()));
    listener.forget();
}

pub fn setup(state: Rc<RefCell<State>>) {
    element("designer-source")
        .unchecked_into::<HtmlSelectElement>()
        .set_value("sample");
    change("designer-source", || {
        let source: HtmlSelectElement = element("designer-source").unchecked_into();
        let enabled = source.value() == "net2";
        let connected = LIVE.with_borrow_mut(|live| {
            live.enabled = enabled;
            live.request += 1;
            live.person = None;
            live.login.is_some()
        });
        element("designer-sample").set_hidden(enabled);
        element("designer-live").set_hidden(!enabled);
        reset_picker(connected);
        draw_preview();
    });
    let list_state = state.clone();
    on_click("designer-live-load", move || {
        let Some(request) = begin() else { return };
        reset_picker(true);
        element("designer-live-load")
            .unchecked_into::<HtmlButtonElement>()
            .set_disabled(true);
        status("Loading people…");
        draw_preview();
        spawn_local(load_people(list_state.clone(), request));
    });
    change("designer-live-person", move || {
        let Some(request) = begin() else { return };
        draw_preview();
        if let Ok(id) = person_picker().value().parse::<i32>() {
            status("Loading person…");
            spawn_local(preview_person(state.clone(), request, id));
        } else {
            status("");
        }
    });
}
