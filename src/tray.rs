use crate::{Action, Sender, icon, model::View};
use anyhow::Result;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashMap},
    sync::{Arc, RwLock},
};
use zbus::{
    Connection, Proxy,
    object_server::SignalEmitter,
    zvariant::{OwnedObjectPath, Value},
};

const ITEM: &str = "/StatusNotifierItem";
const MENU: &str = "/Menu";
const WATCHER: &str = "org.kde.StatusNotifierWatcher";
type Pixmaps = Vec<(i32, i32, Vec<u8>)>;
struct State {
    view: View,
    labels: Vec<String>,
    revision: u32,
}
type Shared = Arc<RwLock<State>>;
struct Item(Shared, Sender);
struct Menu(Shared, Sender);

#[zbus::interface(name = "org.kde.StatusNotifierItem")]
impl Item {
    #[zbus(property)]
    fn category(&self) -> &str {
        "Hardware"
    }
    #[zbus(property)]
    fn id(&self) -> String {
        format!(
            "razer-battery-{:x}",
            Sha256::digest(&self.0.read().unwrap().view.key)
        )
    }
    #[zbus(property)]
    fn title(&self) -> String {
        self.0.read().unwrap().view.name.clone()
    }
    #[zbus(property)]
    fn status(&self) -> &str {
        "Active"
    }
    #[zbus(property)]
    fn window_id(&self) -> i32 {
        0
    }
    #[zbus(property)]
    fn icon_name(&self) -> &str {
        ""
    }
    #[zbus(property)]
    fn icon_pixmap(&self) -> Pixmaps {
        let view = &self.0.read().unwrap().view;
        [16, 22, 24, 32, 48, 64]
            .into_iter()
            .map(|size| {
                let mut pixels = icon::render(view, size);
                for p in pixels.chunks_exact_mut(4) {
                    p.rotate_right(1);
                }
                (size as i32, size as i32, pixels)
            })
            .collect()
    }
    #[zbus(property)]
    fn tool_tip(&self) -> (String, Pixmaps, String, String) {
        let v = &self.0.read().unwrap().view;
        (String::new(), vec![], v.name.clone(), v.status.clone())
    }
    #[zbus(property)]
    fn menu(&self) -> OwnedObjectPath {
        MENU.try_into().unwrap()
    }
    #[zbus(property)]
    fn item_is_menu(&self) -> bool {
        false
    }
    fn activate(&self, _x: i32, _y: i32) {
        let _ = self.1.send(Action::Show);
    }
    fn secondary_activate(&self, _x: i32, _y: i32) {
        let _ = self.1.send(Action::Refresh);
    }
    fn context_menu(&self, _x: i32, _y: i32) {
        let _ = self.1.send(Action::Show);
    }
    fn scroll(&self, _delta: i32, _orientation: &str) {}
    #[zbus(signal)]
    async fn new_icon(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;
    #[zbus(signal)]
    async fn new_tool_tip(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;
    #[zbus(signal)]
    async fn new_title(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;
}

type Props = HashMap<String, Value<'static>>;
type Layout = (i32, Props, Vec<Value<'static>>);
impl Menu {
    fn entries(&self) -> Vec<(i32, Props)> {
        let state = self.0.read().unwrap();
        let mut rows = vec![];
        for (i, label) in state.labels.iter().enumerate() {
            rows.push((
                10 + i as i32,
                Props::from([
                    ("label".into(), Value::from(label.replace('_', "__"))),
                    ("enabled".into(), Value::from(false)),
                ]),
            ));
        }
        for (id, label) in [(1, "Settings…"), (2, "Refresh"), (3, "Quit")] {
            rows.push((id, Props::from([("label".into(), Value::from(label))])));
        }
        rows
    }
    fn click(&self, id: i32, event: &str) {
        if event != "clicked" {
            return;
        }
        let action = match id {
            1 => Action::Show,
            2 => Action::Refresh,
            3 => Action::Quit,
            _ => return,
        };
        let _ = self.1.send(action);
    }
}
#[zbus::interface(name = "com.canonical.dbusmenu")]
impl Menu {
    #[zbus(property)]
    fn version(&self) -> u32 {
        3
    }
    #[zbus(property)]
    fn text_direction(&self) -> &str {
        "ltr"
    }
    #[zbus(property)]
    fn status(&self) -> &str {
        "normal"
    }
    #[zbus(property)]
    fn icon_theme_path(&self) -> Vec<String> {
        vec![]
    }
    #[zbus(out_args("revision", "layout"))]
    fn get_layout(&self, parent: i32, depth: i32, _names: Vec<String>) -> (u32, Layout) {
        let rev = self.0.read().unwrap().revision;
        let mut props = Props::new();
        let mut children = vec![];
        if parent == 0 {
            props.insert("children-display".into(), Value::from("submenu"));
            if depth != 0 {
                children = self
                    .entries()
                    .into_iter()
                    .map(|(id, p)| Value::new((id, p, Vec::<Value>::new())))
                    .collect();
            }
        } else if let Some((_, p)) = self.entries().into_iter().find(|e| e.0 == parent) {
            props = p
        }
        (rev, (parent, props, children))
    }
    fn get_group_properties(&self, ids: Vec<i32>, _names: Vec<String>) -> Vec<(i32, Props)> {
        self.entries()
            .into_iter()
            .filter(|(id, _)| ids.is_empty() || ids.contains(id))
            .collect()
    }
    fn get_property(&self, id: i32, name: &str) -> zbus::fdo::Result<Value<'static>> {
        self.entries()
            .into_iter()
            .find(|e| e.0 == id)
            .and_then(|mut e| e.1.remove(name))
            .ok_or_else(|| zbus::fdo::Error::UnknownProperty(name.into()))
    }
    fn event(&self, id: i32, event: &str, _data: Value<'_>, _timestamp: u32) {
        self.click(id, event)
    }
    fn event_group(&self, events: Vec<(i32, String, Value<'_>, u32)>) -> Vec<i32> {
        for (id, event, _, _) in events {
            self.click(id, &event)
        }
        vec![]
    }
    fn about_to_show(&self, _id: i32) -> bool {
        false
    }
    fn about_to_show_group(&self, _ids: Vec<i32>) -> (Vec<i32>, Vec<i32>) {
        (vec![], vec![])
    }
    #[zbus(signal)]
    async fn layout_updated(
        emitter: &SignalEmitter<'_>,
        revision: u32,
        parent: i32,
    ) -> zbus::Result<()>;
}
struct Slot {
    bus: Connection,
    state: Shared,
    owner: String,
}
impl Slot {
    async fn new(view: View, labels: Vec<String>, tx: &Sender) -> Result<Self> {
        let state = Arc::new(RwLock::new(State {
            view,
            labels,
            revision: 1,
        }));
        let bus = zbus::connection::Builder::session()?
            .serve_at(ITEM, Item(state.clone(), tx.clone()))?
            .serve_at(MENU, Menu(state.clone(), tx.clone()))?
            .build()
            .await?;
        Ok(Self {
            bus,
            state,
            owner: String::new(),
        })
    }
    async fn update(&mut self, view: &View, labels: &[String], owner: &str) -> Result<()> {
        if owner != self.owner {
            if !owner.is_empty() {
                let watcher =
                    Proxy::new(&self.bus, WATCHER, "/StatusNotifierWatcher", WATCHER).await?;
                watcher
                    .call::<_, _, ()>("RegisterStatusNotifierItem", &(ITEM,))
                    .await?;
            }
            self.owner = owner.into();
        }
        let (changed, revision) = {
            let mut s = self.state.write().unwrap();
            let changed = &s.view != view;
            s.view = view.clone();
            let revision = if s.labels != labels {
                s.revision += 1;
                s.labels = labels.to_owned();
                Some(s.revision)
            } else {
                None
            };
            (changed, revision)
        };
        if changed {
            let emitter = SignalEmitter::new(&self.bus, ITEM)?;
            Item::new_icon(&emitter).await?;
            Item::new_tool_tip(&emitter).await?;
            Item::new_title(&emitter).await?;
        }
        if let Some(rev) = revision {
            Menu::layout_updated(&SignalEmitter::new(&self.bus, MENU)?, rev, 0).await?
        }
        Ok(())
    }
}
pub async fn run(bus: Connection, mut rx: tokio::sync::watch::Receiver<Vec<View>>, tx: Sender) {
    let mut slots = BTreeMap::<String, Slot>::new();
    let mut tick = tokio::time::interval(std::time::Duration::from_secs(5));
    loop {
        tokio::select! { _=tick.tick()=>(),res=rx.changed()=>if res.is_err(){break} }
        let views = rx.borrow_and_update().clone();
        let labels: Vec<_> = views.iter().map(View::label).collect();
        let owner = bus
            .call_method(
                Some("org.freedesktop.DBus"),
                "/org/freedesktop/DBus",
                Some("org.freedesktop.DBus"),
                "GetNameOwner",
                &(WATCHER,),
            )
            .await
            .ok()
            .and_then(|m| m.body().deserialize::<String>().ok())
            .unwrap_or_default();
        // The watcher unregisters each icon when its owning bus connection
        // disappears. Close it even if a pending request still holds a clone.
        let removed = slots.extract_if(.., |key, _| !views.iter().any(|v| &v.key == key));
        for (_, slot) in removed {
            if let Err(error) = slot.bus.close().await {
                eprintln!("Remove tray item: {error}");
            }
        }
        for v in views {
            if !slots.contains_key(&v.key) {
                match Slot::new(v.clone(), labels.clone(), &tx).await {
                    Ok(slot) => {
                        slots.insert(v.key.clone(), slot);
                    }
                    Err(e) => {
                        eprintln!("Create tray item: {e}");
                        continue;
                    }
                }
            }
            if let Err(e) = slots
                .get_mut(&v.key)
                .unwrap()
                .update(&v, &labels, &owner)
                .await
            {
                eprintln!("Update tray: {e}")
            }
        }
    }
}

#[cfg(test)]
#[tokio::test]
async fn tray_protocol() {
    let (server, client) = crate::tests::pair().await;
    tokio::task::yield_now().await;
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let view = View::new(
        "test".into(),
        &crate::tests::device("a", "headset"),
        &Default::default(),
    );
    let shared = Arc::new(RwLock::new(State {
        view,
        labels: vec!["Headset".into()],
        revision: 1,
    }));
    server
        .object_server()
        .at(ITEM, Item(shared.clone(), tx.clone()))
        .await
        .unwrap();
    server
        .object_server()
        .at(MENU, Menu(shared, tx))
        .await
        .unwrap();
    let item = Proxy::new(
        &client,
        "org.example.Tray",
        ITEM,
        "org.kde.StatusNotifierItem",
    )
    .await
    .unwrap();
    let images: Pixmaps = item.get_property("IconPixmap").await.unwrap();
    assert_eq!(images.len(), 6);
    let menu = Proxy::new(&client, "org.example.Tray", MENU, "com.canonical.dbusmenu")
        .await
        .unwrap();
    let layout = menu
        .call_method("GetLayout", &(0i32, -1i32, Vec::<String>::new()))
        .await
        .unwrap();
    assert_eq!(layout.body().signature().to_string(), "(u(ia{sv}av))");
    menu.call::<_, _, ()>("Event", &(1i32, "clicked", Value::from(0i32), 0u32))
        .await
        .unwrap();
    assert!(matches!(rx.recv().await, Some(Action::Show)));
}
