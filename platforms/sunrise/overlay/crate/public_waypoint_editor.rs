//! Draft-only waypoint editing. Persistence replaces the live candidate only after a saved result.
use crate::{input::{Edit, TextInput}, language::Language, ui_canvas::Ui, ui_style as style,
    waypoints::{self as model, MarkerKind, Waypoint, WaypointStore}};
use mod_api::ClientHost;
use std::time::Instant;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Owner { pub scope: String, pub started: Instant, pub epoch: u64 }

#[derive(Clone, Copy)]
enum Hit { Field(usize), Kind, Swatch(u32), Save, Cancel }
#[derive(Clone)]
pub enum Action { Save, Cancel, Copy(String), Paste }

#[derive(Clone)]
pub struct Draft {
    pub owner: Owner,
    pub original: Option<Waypoint>,
    dimension: String,
    fields: [TextInput; 5],
    kind: MarkerKind,
    focus: usize,
    hits: Vec<([f32; 4], Hit)>,
    pub error: String,
}
const COLORS: [u32; 8] = [0xffcc55, 0x80c7ff, 0x8de0a6, 0xff8f91, 0xc3a3ff, 0xffb76b, 0xeeeeee, 0x5bcfcf];

impl Draft {
    pub fn new(owner: Owner, original: Option<Waypoint>, dimension: String, position: [f64; 3], name: String) -> Self {
        let (name, dimension, position, color, kind) = original.as_ref().map(|w|
            (w.name.clone(), w.dimension.clone(), w.position, w.color, w.kind))
            .unwrap_or((name, dimension, position, COLORS[0], MarkerKind::Pin));
        Self { owner, original, dimension, fields: [TextInput::new(name), TextInput::new(format!("#{color:06X}")),
            TextInput::new(position[0].to_string()), TextInput::new(position[1].to_string()), TextInput::new(position[2].to_string())],
            kind, focus: 0, hits: Vec::new(), error: String::new() }
    }
    fn limit(&self) -> usize { match self.focus { 0 => 48, 1 => 7, _ => 24 } }
    pub fn insert(&mut self, text: &str) {
        let limit = self.limit(); self.fields[self.focus].insert(text, limit);
        self.error.clear(); self.hits.clear();
    }
    pub fn key(&mut self, key: &str, modifiers: u32) -> Option<Action> {
        self.hits.clear();
        match key {
            "key.keyboard.escape" => return Some(Action::Cancel),
            "key.keyboard.enter" | "key.keyboard.kp.enter" => return Some(Action::Save),
            "key.keyboard.tab" => {
                self.focus = (self.focus + if modifiers & 1 != 0 { 4 } else { 1 }) % 5;
                return None;
            }
            _ => {}
        }
        match self.fields[self.focus].key(key, modifiers & 2 != 0, modifiers & 1 != 0) {
            Edit::Copy(text) => Some(Action::Copy(text)), Edit::Paste => Some(Action::Paste), _ => None,
        }
    }
    pub fn pressed(&mut self, mouse: [f32; 2]) -> Option<Action> {
        let hit = self.hits.iter().find(|(rect, _)| style::contains(*rect, mouse)).map(|(_, hit)| *hit);
        self.hits.clear();
        match hit {
            Some(Hit::Field(i)) => { self.focus = i; self.fields[i].anchor = Some(0); self.fields[i].cursor = self.fields[i].value.len(); None }
            Some(Hit::Kind) => { self.kind = self.kind.next(); None }
            Some(Hit::Swatch(color)) => { self.fields[1] = TextInput::new(format!("#{color:06X}")); self.error.clear(); None }
            Some(Hit::Save) => Some(Action::Save), Some(Hit::Cancel) => Some(Action::Cancel), _ => None,
        }
    }
    pub fn current(&self, owner: Option<&Owner>, store: &WaypointStore) -> bool {
        if owner != Some(&self.owner) { return false; }
        let points = store.all(&self.owner.scope);
        match &self.original { Some(old) => points.iter().any(|point| **point == *old), None => points.len() < model::MAX_WAYPOINTS_PER_SERVER }
    }
    pub fn candidate(&self, store: &WaypointStore, language: Language) -> Result<WaypointStore, String> {
        let position = model::parse_coordinates([self.fields[2].value.as_str(), self.fields[3].value.as_str(), self.fields[4].value.as_str()])
            .map_err(|_| language.text("Проверьте X/Y/Z и границы мира.", "Check X/Y/Z and world bounds.").to_owned())?;
        let color = model::parse_color(&self.fields[1].value)
            .map_err(|_| language.text("Укажите цвет #RRGGBB.", "Use the #RRGGBB color format.").to_owned())?;
        let mut next = store.clone();
        let result = if let Some(old) = &self.original {
            next.edit(&self.owner.scope, &Waypoint { id: old.id, name: self.fields[0].value.clone(), dimension: self.dimension.clone(), position, color, kind: self.kind })
        } else {
            next.add(&self.owner.scope, &self.dimension, &self.fields[0].value, position, color)
                .and_then(|id| next.set_kind(&self.owner.scope, id, self.kind))
        };
        result.map_err(|_| language.text("Проверьте имя и доступность точки.", "Check the name and waypoint availability.").to_owned())?;
        Ok(next)
    }
    pub fn paint(&mut self, ui: &mut Ui<'_>, language: Language, mouse: [f32; 2]) {
        self.hits.clear();
        let size = ui.canvas.size();
        if size[0] < 240.0 || size[1] < 200.0 { return; }
        let mut form = model::EditorLayout::new(size);
        if form.compact { for rect in &mut form.coordinates { rect[1] = form.save[1] - 24.0; } }
        ui.fill(form.panel, 0xf2111520);
        let [x, y, width, _] = form.panel;
        let title = if self.error.is_empty() { language.text("Точка", "Waypoint") } else { &self.error };
        ui.text(&ui.clip(title, width - 28.0), [x + 14.0, y + 10.0], if self.error.is_empty() { style::TEXT } else { 0xe39b87 }, 1.0);
        ui.text(&ui.clip(&self.dimension, width - 28.0), [x + 14.0, y + 26.0], style::MUTED, 1.0);
        for (i, rect) in [form.name, form.color, form.coordinates[0], form.coordinates[1], form.coordinates[2]].into_iter().enumerate() {
            let caption = match i { 0 => language.text("Имя", "Name"), 1 => "#RRGGBB", 2 => "X", 3 => "Y", _ => "Z" };
            if !form.compact || i < 2 { ui.text(caption, [rect[0], rect[1] - 10.0], style::MUTED, 1.0); }
            let prefix = if form.compact && i >= 2 { format!("{caption}: ") } else { String::new() };
            field(ui, rect, &self.fields[i], self.focus == i, &prefix, mouse);
            self.hits.push((rect, Hit::Field(i)));
        }
        let label = ui.clip(self.kind.label_in(language), form.kind[2] - 20.0);
        ui.button(form.kind, &label, false, mouse);
        ui.icon(crate::public_hud::icon(self.kind), [form.kind[0] + 3.0, form.kind[1] + 5.0, 10.0, 10.0], style::TEXT);
        self.hits.push((form.kind, Hit::Kind));
        for (rect, color) in form.swatches.into_iter().zip(COLORS) { ui.fill(rect, 0xff000000 | color); self.hits.push((rect, Hit::Swatch(color))); }
        ui.button(form.cancel, language.text("Отмена", "Cancel"), false, mouse);
        ui.button(form.save, language.text("Сохранить", "Save"), false, mouse);
        self.hits.push((form.cancel, Hit::Cancel)); self.hits.push((form.save, Hit::Save));
    }
}

fn field(ui: &mut Ui<'_>, rect: [f32; 4], input: &TextInput, focus: bool, prefix: &str, mouse: [f32; 2]) {
    ui.button(rect, "", focus, mouse);
    let left = rect[0] + 5.0;
    let x = left + ui.width(prefix);
    let right = rect[0] + rect[2] - 5.0;
    let width = (right - x).max(0.0);
    let mut start = 0;
    if focus {
        while ui.width(&input.value[start..input.cursor]) > width * 0.7 {
            let Some(c) = input.value[start..input.cursor].chars().next() else { break; };
            start += c.len_utf8();
        }
    }
    ui.canvas.push_clip([left, rect[1] + 2.0, right, rect[1] + rect[3] - 2.0]);
    if focus {
        let selection = input.selection();
        let a = selection.start.max(start);
        let b = selection.end.max(start);
        let from = (x + ui.width(&input.value[start..a])).min(right);
        let to = (x + ui.width(&input.value[start..b])).min(right);
        if to > from { ui.rect([from, rect[1] + 3.0, to - from, rect[3] - 6.0], 0x665f8091); }
    }
    ui.text(prefix, [left, rect[1] + 6.0], style::MUTED, 1.0);
    ui.text(&input.value[start..], [x, rect[1] + 6.0], style::TEXT, 1.0);
    if focus {
        let caret = x + ui.width(&input.value[start..input.cursor]);
        ui.rect([caret, rect[1] + 5.0, 1.0, rect[3] - 10.0], 0xffe3ebf3);
    }
    ui.canvas.pop();
}

pub fn owner(host: &dyn ClientHost) -> Option<Owner> {
    if !host.on("draimhorizon") { return None; }
    let server = host.client_session().client_server()?;
    if server.integrated_local { return None; }
    let remote = crate::client_host::RemoteSession { address: server.address?.to_owned(), uuid: host.local_player()?.uuid(), name: String::new() };
    let epoch = host.local_player()?.entity().epoch().get();
    crate::client_state::state(|c| (c.scope == remote.scope() && c.own == remote.uuid)
        .then(|| Owner { scope: c.scope.clone(), started: c.started, epoch }))
}

/// Same candidate-save-before-replace contract as the native manual editor, with stale-record refusal.
pub fn save(host: &dyn ClientHost, draft: &Draft, language: Language) -> Result<(), String> {
    let actual = owner(host);
    let changed = || language.text("Точка или мир изменились. Откройте редактор снова.", "The waypoint or world changed. Reopen the editor.").to_owned();
    crate::client_state::state(|c| {
        if actual.as_ref() != Some(&draft.owner) || c.scope != draft.owner.scope || c.started != draft.owner.started { return Err(changed()); }
        let path = c.root.join("waypoints.json");
        let store = c.waypoints.as_mut().ok_or_else(changed)?;
        persist(store, draft, actual.as_ref(), &path, language)
    })
}

fn persist(store: &mut WaypointStore, draft: &Draft, owner: Option<&Owner>, path: &std::path::Path, language: Language) -> Result<(), String> {
    if !draft.current(owner, store) { return Err(language.text("Точка или мир изменились.", "The waypoint or world changed.").into()); }
    let next = draft.candidate(store, language)?;
    next.save(path).map_err(|_| language.text("Не удалось записать точки. Прежние данные сохранены.", "Could not save waypoints. Previous data was retained.").to_owned())?;
    *store = next;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> (Draft, WaypointStore) {
        let mut store = WaypointStore::default();
        store.add("scope", "overworld", "Home", [1.25, 64.0, 2.5], 0xffcc55).unwrap();
        let point = store.all("scope")[0].clone();
        (Draft::new(Owner { scope: "scope".into(), started: Instant::now(), epoch: 1 }, Some(point), String::new(), [0.0; 3], String::new()), store)
    }
    #[test]
    fn edit_preserves_id_and_decimal_coordinates_until_deliberately_changed() {
        let (mut d, store) = fixture();
        let old = d.original.clone().unwrap();
        d.fields[0] = TextInput::new("Portal".into()); d.fields[3] = TextInput::new("70.5".into()); d.kind = MarkerKind::Portal;
        let next = d.candidate(&store, Language::English).unwrap();
        let value = next.all("scope")[0];
        assert_eq!(value.id, old.id); assert_eq!(value.position, [1.25, 70.5, 2.5]); assert_eq!(value.kind, MarkerKind::Portal);
        assert_eq!(store.all("scope")[0], &old);
    }
    #[test]
    fn stale_owner_removed_or_edited_record_is_refused() {
        let (d, mut store) = fixture();
        assert!(d.current(Some(&d.owner), &store));
        assert!(!d.current(None, &store));
        assert!(!d.current(Some(&Owner { epoch: 2, ..d.owner.clone() }), &store));
        assert!(!d.current(Some(&Owner { started: d.owner.started + std::time::Duration::from_secs(1), ..d.owner.clone() }), &store));
        store.rename("scope", d.original.as_ref().unwrap().id, "Other").unwrap();
        assert!(!d.current(Some(&d.owner), &store));
        store.remove("scope", d.original.as_ref().unwrap().id).unwrap();
        assert!(!d.current(Some(&d.owner), &store));
    }
    #[test]
    fn invalid_fields_leave_store_and_draft_available() {
        let (mut d, store) = fixture(); let old = store.all("scope").into_iter().cloned().collect::<Vec<_>>();
        for (field, value) in [(0, ""), (1, "#zzzzzz"), (2, "NaN"), (3, "2049")] {
            let saved = d.fields[field].clone(); d.fields[field] = TextInput::new(value.into());
            assert!(d.candidate(&store, Language::English).is_err());
            assert_eq!(store.all("scope").into_iter().cloned().collect::<Vec<_>>(), old); d.fields[field] = saved;
        }
    }
    #[test]
    fn failed_save_never_replaces_live_data_or_destroys_the_draft() {
        let (mut d, mut store) = fixture(); let original = d.original.clone().unwrap();
        d.fields[0] = TextInput::new("Edited".into());
        // The current directory is an invalid file target; the real save boundary refuses it.
        assert!(persist(&mut store, &d, Some(&d.owner), std::path::Path::new("."), Language::English).is_err());
        assert_eq!(store.all("scope")[0], &original); assert_eq!(d.fields[0].value, "Edited");
    }
    #[test]
    fn new_markers_preserve_kind_and_refuse_a_full_store() {
        let (old, mut store) = fixture();
        let mut d = Draft::new(old.owner.clone(), None, "minecraft:overworld".into(), [1.5, 65.0, -2.0], "#Home".into());
        d.kind = MarkerKind::Star;
        let next = d.candidate(&store, Language::English).unwrap();
        assert_eq!(next.all("scope")[1].name, "#Home"); assert_eq!(next.all("scope")[1].kind, MarkerKind::Star);
        assert_eq!(next.all("scope")[1].position, [1.5, 65.0, -2.0]);
        for i in 1..model::MAX_WAYPOINTS_PER_SERVER { store.add("scope", "overworld", &format!("P{i}"), [0.0, 64.0, 0.0], 0).unwrap(); }
        assert!(!d.current(Some(&d.owner), &store)); assert!(d.candidate(&store, Language::English).is_err());
    }
    #[test]
    fn compact_form_has_nonoverlapping_targets_and_native_keyboard_editing() {
        use crate::gui_canvas::{Canvas, Measure};
        struct Font; impl Measure for Font { fn width(&self, text: &str) -> f32 { text.chars().count() as f32 * 6.0 } }
        for size in [[240.0, 200.0], [640.0, 360.0]] { for language in [Language::Russian, Language::English] {
            let (mut d, _) = fixture(); let mut canvas = Canvas::new(size);
            let mut ui = Ui { canvas: &mut canvas, measure: &Font, prefs: style::Preferences::default() };
            d.paint(&mut ui, language, [0.0; 2]);
            for (i, (a, _)) in d.hits.iter().enumerate() {
                assert!(a[0] >= 0.0 && a[1] >= 0.0 && a[0]+a[2] <= size[0] && a[1]+a[3] <= size[1]);
                for (b, _) in d.hits.iter().skip(i+1) { assert!(a[0]+a[2] <= b[0] || b[0]+b[2] <= a[0] || a[1]+a[3] <= b[1] || b[1]+b[3] <= a[1]); }
            }
            d.key("key.keyboard.a", 2); d.insert("Дом");
            assert_eq!(d.fields[0].value, "Дом");
            assert!(matches!(d.key("key.keyboard.c", 2), Some(Action::Copy(_))));
            d.key("key.keyboard.tab", 0); assert_eq!(d.focus, 1);
            d.key("key.keyboard.tab", 1); assert_eq!(d.focus, 0);
            assert!(matches!(d.key("key.keyboard.escape", 0), Some(Action::Cancel)));
        }}
    }
    #[test]
    fn long_unicode_input_scrolls_to_the_caret_and_keeps_selection_clipped() {
        use crate::gui_canvas::{Canvas, Measure, Op};
        struct Font; impl Measure for Font { fn width(&self, text: &str) -> f32 { text.chars().count() as f32 * 6.0 } }
        let mut input = TextInput::new("Очень длинное название точки".into());
        input.anchor = Some(0);
        let mut canvas = Canvas::new([240.0, 200.0]);
        field(&mut Ui { canvas: &mut canvas, measure: &Font, prefs: style::Preferences::default() }, [24.0, 50.0, 70.0, 22.0], &input, true, "X: ", [0.0; 2]);
        let ops = canvas.finish();
        let (clip, children) = ops.iter().find_map(|op| match op { Op::Scope { scissor: Some(clip), children, .. } => Some((clip, children)), _ => None }).unwrap();
        assert!(children.iter().any(|op| matches!(op, Op::Text { text, .. } if !text.is_empty() && input.value.ends_with(text) && text.chars().count() < input.value.chars().count())));
        for op in children { if let Op::Fill { rect, .. } = op {
            assert!(rect[0] >= clip[0] && rect[0] + rect[2] <= clip[0] + clip[2]);
        }}
        assert!(children.iter().any(|op| matches!(op, Op::Fill { rect, .. } if rect[2] == 1.0)));
    }
}
