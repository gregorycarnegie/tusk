//! Read-only Net2 preview. Records and images live here, outside the design.
use std::{cell::RefCell, collections::HashMap, rc::Rc};

use serde_json::Value;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::spawn_local;
use web_sys::{HtmlButtonElement, HtmlSelectElement};

use crate::{
    client::{element, on_click},
    designer::client::draw_preview,
    designer::design::{MAX_IMAGE_BYTES, PreviewImage},
    designer::fields::{self, CardField, Source},
    net2::client::{call, fill, user_image},
    net2::{User, field, read_named, read_user, read_users, text},
    reader::State,
};

pub struct Person {
    pub user: User,
    fields: HashMap<&'static str, String>,
    access_level_id: Option<i64>,
    pub portrait: Option<PreviewImage>,
}

impl Person {
    pub fn value(&self, card_field: &CardField) -> String {
        card_field
            .name_value(&self.user.first, &self.user.middle, &self.user.last)
            .or_else(|| self.fields.get(card_field.key).cloned())
            .unwrap_or_default()
    }
}

fn profile_value(profile: &Value, source: Source) -> Option<String> {
    Some(match source {
        Source::Profile(key) => text(profile, key),
        Source::Date(key) => short_date(&text(profile, key)),
        Source::Flag(key, yes, no) => field(profile, key)
            .and_then(Value::as_bool)
            .map_or("", |flag| if flag { yes } else { no })
            .into(),
        Source::Custom(id) => field(profile, "customFields")
            .and_then(Value::as_array)
            .and_then(|fields| {
                fields
                    .iter()
                    .find(|entry| field(entry, "id").and_then(Value::as_i64) == Some(id))
            })
            .map(|entry| text(entry, "value"))
            .unwrap_or_default(),
        _ => return None,
    })
}

fn short_date(value: &str) -> String {
    let Some(date) = value.get(..10).filter(|date| *date >= "1900") else {
        return String::new();
    };
    let parts: Vec<_> = date.split('-').collect();
    if let [year, month, day] = parts.as_slice()
        && [year.len(), month.len(), day.len()] == [4, 2, 2]
        && parts
            .iter()
            .all(|part| part.bytes().all(|byte| byte.is_ascii_digit()))
    {
        return format!("{day}/{month}/{year}");
    }
    String::new()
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
    Ok(Person {
        user,
        fields: fields::all()
            .filter_map(|entry| Some((entry.key, profile_value(&profile, entry.source)?)))
            .collect(),
        access_level_id: field(&profile, "doorAccessPermissionSet").and_then(first_access_level),
        portrait: None,
    })
}

async fn preview_read(state: &Rc<RefCell<State>>, request: u64, path: &str) -> Option<String> {
    if !current_request(request) {
        return None;
    }
    call(state, "GET", path, None).await.ok()
}

async fn department(state: &Rc<RefCell<State>>, request: u64, id: i32) -> Option<String> {
    let body = preview_read(state, request, &format!("/users/{id}/departments")).await?;
    let values: Vec<Value> = serde_json::from_str(&body).ok()?;
    values.first().map(|department| text(department, "name"))
}

async fn access_level(state: &Rc<RefCell<State>>, request: u64, person: &Person) -> Option<String> {
    let id = if let Some(id) = person.access_level_id {
        id
    } else {
        let body = preview_read(
            state,
            request,
            &format!("/users/{}/doorpermissionset", person.user.id),
        )
        .await?;
        first_access_level(&serde_json::from_str(&body).ok()?)?
    };
    let list = preview_read(state, request, "/accesslevels").await?;
    read_named(&list)
        .into_iter()
        .find(|(key, _)| i64::from(*key) == id)
        .map(|(_, name)| name)
}

fn first_access_level(set: &Value) -> Option<i64> {
    field(set, "accessLevels")?
        .as_array()?
        .first()
        .map_or(Some(0), Value::as_i64)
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
    if let Some(name) = department(&state, request, id).await {
        person.fields.insert("department", name);
    }
    if let Some(name) = access_level(&state, request, &person).await {
        person.fields.insert("access-level", name);
    }
    if !current_request(request) {
        return;
    }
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
