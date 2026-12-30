use crate::SidebarUi;
use crate::element::{ElementId, EntityRef};
use crate::input::{Key, Modifiers};
use crate::intent::{HostAction, UiIntent};
use crate::overlays::{FormKind, MenuItem, Overlay};
use dot_term_core::{Intent, Model, PaneId, RailMode, SpaceId, TabId};

#[derive(Clone, Debug)]
pub(crate) enum Action {
    Domain(Intent),
    NewSpace,
    NewFolder,
    RenameFolder(String),
    MoveToFolder(TabId),
    RenameSpace(SpaceId),
    EditSpaceIcon(SpaceId),
    EditSpaceAccent(SpaceId),
    EditSpaceRules(SpaceId),
    DeleteSpace(SpaceId),
    RenameTab(TabId),
    DirectoryTitleMenu(TabId),
    EditDirectoryTitle(String),
    HostGlyphMenu(String),
    EditHostGlyphIcon(String),
    EditHostGlyphColor(String),
    MoveTab(TabId),
    CloseTab(TabId),
    KillPane(TabId, PaneId),
    Host(HostAction),
    Settings,
    CloseSettings,
    EditSetting(String),
    ResetSetting(String),
    ReplaceKeybind(usize),
    RemoveKeybind(String, String),
    EditorCommand { key: Key, target: ElementId },
    Submenu { title: String, items: Vec<MenuItem> },
    Confirm { label: String, action: Box<Action> },
    Close,
}

impl Action {
    pub(crate) fn prune(&mut self, model: &Model) -> bool {
        match self {
            Self::Submenu { items, .. } => items.retain_mut(|item| item.prune(model)),
            Self::Confirm { action, .. } => return action.prune(model),
            _ => {}
        }
        self.exists(model)
    }

    pub(crate) fn exists(&self, model: &Model) -> bool {
        match self {
            Self::Domain(
                Intent::ActivateTab(id)
                | Intent::CloseTab(id)
                | Intent::CloseOthers(id)
                | Intent::CloseBelow(id)
                | Intent::ReturnToAuto(id)
                | Intent::MoveTabToNewWindow(id)
                | Intent::RenameTab { id, .. }
                | Intent::PinTab { id, .. }
                | Intent::MoveTab { id, .. },
            )
            | Self::RenameTab(id)
            | Self::DirectoryTitleMenu(id)
            | Self::MoveTab(id)
            | Self::MoveToFolder(id)
            | Self::CloseTab(id)
            | Self::Host(HostAction::CloseTab(id) | HostAction::MoveTabToNewWindow(id)) => {
                EntityRef::Tab(*id).exists(model)
            }
            Self::Domain(Intent::AssignTab { id, space_id }) => {
                EntityRef::Tab(*id).exists(model) && EntityRef::Space(space_id).exists(model)
            }
            Self::Domain(
                Intent::SelectSpace(id)
                | Intent::ToggleSpace(id)
                | Intent::RenameSpace { id, .. }
                | Intent::EditSpace { id, .. }
                | Intent::MoveSpace { id, .. },
            )
            | Self::RenameSpace(id)
            | Self::EditSpaceIcon(id)
            | Self::EditSpaceAccent(id)
            | Self::EditSpaceRules(id)
            | Self::DeleteSpace(id) => EntityRef::Space(id).exists(model),
            Self::Domain(Intent::DeleteSpace { id, destination }) => {
                model.spaces.len() > 1
                    && EntityRef::Space(id).exists(model)
                    && destination
                        .as_ref()
                        .is_none_or(|id| EntityRef::Space(id).exists(model))
            }
            Self::Domain(
                Intent::RenameFolder { id, .. }
                | Intent::ToggleFolder(id)
                | Intent::DeleteFolder(id)
                | Intent::MoveFolder { id, .. }
                | Intent::NewTabInFolder(id),
            )
            | Self::RenameFolder(id) => EntityRef::Folder(id).exists(model),
            Self::Domain(Intent::AssignFolder { tab_id, folder_id }) => {
                EntityRef::Tab(*tab_id).exists(model)
                    && folder_id
                        .as_ref()
                        .is_none_or(|id| EntityRef::Folder(id).exists(model))
            }
            Self::KillPane(tab, pane)
            | Self::Host(
                HostAction::FocusPane(tab, pane)
                | HostAction::ClosePane(tab, pane)
                | HostAction::KillPane(tab, pane)
                | HostAction::DetachPane { tab, pane, .. },
            ) => EntityRef::Pane(*tab, *pane).exists(model),
            Self::Host(HostAction::JoinTab { source, tab }) => {
                EntityRef::Tab(*source).exists(model) && EntityRef::Tab(*tab).exists(model)
            }
            Self::EditorCommand { target, .. } => target.exists(model),
            Self::Confirm { action, .. } => action.exists(model),
            Self::Submenu { items, .. } => items.iter().any(|item| item.action.exists(model)),
            // Foreign tabs and adoptable panes are deliberately outside this model.
            _ => true,
        }
    }
}

impl SidebarUi {
    pub(crate) fn activate_element(
        &mut self,
        model: &Model,
        id: ElementId,
        intents: &mut Vec<UiIntent>,
    ) {
        if !id.exists(model) {
            return;
        }
        match id {
            ElementId::Search => intents.push(UiIntent::Host(HostAction::SearchTabs)),
            ElementId::RecordShortcut => self.toggle_shortcut_recording(),
            ElementId::Refresh => intents.push(UiIntent::Refresh),
            ElementId::CreateFolder => self.open_create_folder(),
            ElementId::Folder(id) => intents.push(UiIntent::Domain(Intent::ToggleFolder(id))),
            ElementId::SettingsCategory(category) => self.settings_select_category(category),
            ElementId::SettingsSearch => {
                self.focused = Some(ElementId::SettingsSearch);
                self.reset_caret();
                self.frame.dirty = true;
            }
            ElementId::SettingsRecord => self.toggle_settings_recording(intents),
            ElementId::ResetSettings => self.run_action(model, reset_settings(), intents),
            ElementId::CreateSpace => self.open_create_space(),
            ElementId::NewTab => {
                self.hide_settings();
                intents.push(UiIntent::Domain(Intent::NewTab));
            }
            ElementId::Settings | ElementId::SettingsTab => self.open_settings(),
            ElementId::CloseSettingsTab => self.close_settings(),
            ElementId::Rail => intents.push(UiIntent::Domain(toggle_rail(model))),
            ElementId::Space(id) => {
                self.sidebar.scroll = 0;
                self.frame.dirty = true;
                intents.push(UiIntent::Domain(Intent::SelectSpace(id)));
                self.start_effect(model);
            }
            ElementId::Tab(id) => {
                self.hide_settings();
                intents.push(UiIntent::Domain(Intent::ActivateTab(id)));
                self.start_effect(model);
            }
            ElementId::Pane(id, pane) => {
                self.hide_settings();
                intents.push(UiIntent::Domain(Intent::ActivateTab(id)));
                intents.push(UiIntent::Host(HostAction::FocusPane(id, pane)));
                self.start_effect(model);
            }
            ElementId::SpaceTitle => intents.push(UiIntent::Domain(Intent::ToggleSpace(
                model.selected_space.clone(),
            ))),
            ElementId::CloseTab(id) => self.close_tab(model, id, intents),
            ElementId::ClosePane(tab, pane) => {
                intents.push(UiIntent::Host(if model.settings.confirm_close {
                    HostAction::ClosePane(tab, pane)
                } else {
                    HostAction::KillPane(tab, pane)
                }));
            }
            ElementId::Menu(id) => {
                let action = match self.overlays.current() {
                    Some(Overlay::Menu(menu)) => menu
                        .items
                        .iter()
                        .find(|item| item.id == id && item.enabled)
                        .map(|item| item.action.clone()),
                    _ => None,
                };
                if let Some(action) = action {
                    self.run_action(model, action, intents);
                }
            }
            ElementId::Setting(key) => {
                self.settings_focus_setting(model, &key);
                self.edit_setting(model, &key, intents);
            }
            ElementId::MenuRemove(id) => {
                let remove = match self.overlays.current() {
                    Some(Overlay::Menu(menu)) => menu
                        .items
                        .iter()
                        .find(|item| item.id == id)
                        .and_then(|item| item.remove.clone()),
                    _ => None,
                };
                if let Some(remove) = remove {
                    self.run_action(model, remove, intents);
                }
            }
            ElementId::Submit => self.submit_form(model, intents),
            ElementId::Cancel => self.back(),
            id @ (ElementId::ColorSwatch(_)
            | ElementId::ColorFormat
            | ElementId::ColorReset
            | ElementId::ColorOriginal) => self.color_action(id),
            ElementId::ColorPlane | ElementId::ColorHue => {}
            ElementId::Editor
            | ElementId::Scrollbar(_)
            | ElementId::Slider(_)
            | ElementId::SettingsEntry => {}
        }
    }

    pub(crate) fn run_action(
        &mut self,
        model: &Model,
        action: Action,
        intents: &mut Vec<UiIntent>,
    ) {
        if !action.exists(model) {
            return;
        }
        match action {
            Action::Domain(intent) => {
                intents.push(UiIntent::Domain(intent));
                self.dismiss();
            }
            Action::NewSpace => self.open_create_space(),
            Action::NewFolder => self.open_create_folder(),
            Action::RenameFolder(id) => {
                if let Some(folder) = model.folders.iter().find(|f| f.id == id) {
                    self.open_form("Rename folder", FormKind::RenameFolder(id), &folder.name);
                }
            }
            Action::MoveToFolder(tab_id) => {
                let mut items: Vec<_> = model
                    .selected_folders()
                    .map(|folder| {
                        MenuItem::new(
                            folder.id.clone(),
                            folder.name.clone(),
                            Action::Domain(Intent::AssignFolder {
                                tab_id,
                                folder_id: Some(folder.id.clone()),
                            }),
                        )
                    })
                    .collect();
                items.push(MenuItem::new(
                    "ungroup",
                    "Remove from folder",
                    Action::Domain(Intent::AssignFolder {
                        tab_id,
                        folder_id: None,
                    }),
                ));
                self.push_menu("Move to folder", items);
            }
            Action::RenameSpace(id) => {
                if let Some(space) = model.spaces.iter().find(|s| s.id == id) {
                    self.open_form("Rename space", FormKind::RenameSpace(id), &space.name);
                }
            }
            Action::EditSpaceIcon(id) => {
                if let Some(space) = model.spaces.iter().find(|s| s.id == id) {
                    self.open_form("Space icon", FormKind::SpaceIcon(id), &space.icon);
                }
            }
            Action::EditSpaceAccent(id) => {
                if let Some(space) = model.spaces.iter().find(|s| s.id == id) {
                    self.open_color_form(
                        "Space accent",
                        FormKind::SpaceAccent(id),
                        space.accent.as_deref().unwrap_or(""),
                        None,
                        crate::theme::Theme::parse_color(&model.settings.accent)
                            .unwrap_or(self.theme.accent),
                    );
                }
            }
            Action::EditSpaceRules(id) => {
                if let Some(space) = model.spaces.iter().find(|s| s.id == id) {
                    self.open_form(
                        "Routing rules (JSON)",
                        FormKind::SpaceRules(id),
                        &serde_json::to_string(&space.rules).unwrap_or_else(|_| "[]".into()),
                    );
                }
            }
            Action::RenameTab(id) => {
                if self.sidebar.title_rects.iter().any(|(tab, _)| *tab == id) {
                    self.dismiss();
                    self.start_rename(model, id);
                } else if let Some(tab) = model.tabs.get(&id) {
                    self.open_form("Rename tab", FormKind::RenameTab(id), tab.display_title());
                }
            }
            Action::DirectoryTitleMenu(id) => self.open_directory_title_menu(model, id),
            Action::EditDirectoryTitle(path) => self.open_directory_title_form(model, path),
            Action::HostGlyphMenu(host) => self.open_host_glyph_menu(model, host),
            Action::EditHostGlyphIcon(host) => self.open_host_glyph_icon_form(model, host),
            Action::EditHostGlyphColor(host) => self.open_host_glyph_color_form(model, host),
            Action::MoveTab(id) => {
                let items = model
                    .spaces
                    .iter()
                    .map(|space| {
                        let mut item = MenuItem::new(
                            space.id.clone(),
                            space.name.clone(),
                            Action::Domain(Intent::AssignTab {
                                id,
                                space_id: space.id.clone(),
                            }),
                        );
                        item.enabled = model
                            .tabs
                            .get(&id)
                            .is_some_and(|tab| tab.space_id != space.id);
                        item
                    })
                    .collect();
                self.push_menu("Move to space", items);
            }
            Action::DeleteSpace(id) => {
                if model.spaces.len() <= 1 {
                    return;
                }
                if model.tabs.values().any(|tab| tab.space_id == id) {
                    let items = model
                        .spaces
                        .iter()
                        .filter(|space| space.id != id)
                        .map(|space| {
                            MenuItem::new(
                                space.id.clone(),
                                format!("Move tabs to {}", space.name),
                                Action::Confirm {
                                    label: "Move tabs and delete space?".into(),
                                    action: Box::new(Action::Domain(Intent::DeleteSpace {
                                        id: id.clone(),
                                        destination: Some(space.id.clone()),
                                    })),
                                },
                            )
                        })
                        .collect();
                    self.push_menu("Choose destination", items);
                } else {
                    self.run_action(
                        model,
                        Action::Confirm {
                            label: "Delete empty space?".into(),
                            action: Box::new(Action::Domain(Intent::DeleteSpace {
                                id,
                                destination: None,
                            })),
                        },
                        intents,
                    );
                }
            }
            Action::CloseTab(id) => self.close_tab(model, id, intents),
            Action::Settings => self.open_settings(),
            Action::CloseSettings => self.close_settings(),
            Action::EditSetting(key) => self.edit_setting(model, &key, intents),
            Action::ReplaceKeybind(index) => self.replace_keybind(model, index),
            Action::RemoveKeybind(action, chord) => {
                self.remove_keybind(model, &action, &chord, intents)
            }
            Action::ResetSetting(key) => self.reset_setting(model, &key, intents),
            Action::EditorCommand { key, target } => {
                self.restore_editor(target);
                self.key(
                    model,
                    key,
                    Modifiers {
                        control: true,
                        ..Modifiers::default()
                    },
                    intents,
                );
            }
            Action::Submenu { title, items } => self.push_menu(title, items),
            Action::Confirm { label, action } => self.confirm(label, "", "Confirm", *action),
            Action::KillPane(tab, pane) => {
                intents.push(UiIntent::Host(HostAction::KillPane(tab, pane)));
                self.dismiss();
            }
            Action::Host(action) => {
                intents.push(UiIntent::Host(action));
                self.dismiss();
            }
            Action::Close => self.back(),
        }
    }

    pub(crate) fn open_directory_title_menu(&mut self, model: &Model, id: TabId) {
        let Some(tab) = model.tabs.get(&id) else {
            return;
        };
        let home = tab.home.as_deref().or(model.home.as_deref());
        let Some(shared) = dot_term_core::directories::canonical_key(&tab.cwd, home) else {
            return;
        };
        let Some(host) = dot_term_core::hosts::target_host(&tab.host, &tab.domain) else {
            self.open_directory_title_form(model, shared);
            return;
        };
        let scoped = dot_term_core::directories::scoped_key(&host, &shared);
        let shared_existing =
            dot_term_core::directories::find_exact(&model.settings.directory_titles, &shared)
                .map(|(_, title)| title);
        let scoped_existing =
            dot_term_core::directories::find_exact(&model.settings.directory_titles, &scoped)
                .map(|(_, title)| title);
        let shared_owned = model.is_directory_title_owned(&shared);
        let scoped_owned = model.is_directory_title_owned(&scoped);
        let mut all_item = MenuItem::new(
            "shared",
            format!("All hosts ({shared})"),
            Action::EditDirectoryTitle(shared.clone()),
        )
        .enabled(!shared_owned);
        if let Some(title) = shared_existing {
            all_item.hint = title.to_owned();
        }
        let mut host_item = MenuItem::new(
            "scoped",
            format!("{host} ({scoped})"),
            Action::EditDirectoryTitle(scoped.clone()),
        )
        .enabled(!scoped_owned);
        if let Some(title) = scoped_existing {
            host_item.hint = title.to_owned();
        }
        let mut items = vec![all_item, host_item];
        if scoped_existing.is_some() && !scoped_owned {
            items.push(MenuItem::new(
                "clear-scoped",
                format!("Clear {scoped}"),
                Action::Domain(Intent::SetDirectoryTitle {
                    path: scoped,
                    title: String::new(),
                }),
            ));
        }
        if shared_existing.is_some() && !shared_owned {
            items.push(MenuItem::new(
                "clear-shared",
                format!("Clear {shared}"),
                Action::Domain(Intent::SetDirectoryTitle {
                    path: shared,
                    title: String::new(),
                }),
            ));
        }
        self.push_menu("Directory title", items);
    }

    pub(crate) fn open_directory_title_form(&mut self, model: &Model, path: String) {
        if model.is_directory_title_owned(&path) {
            return;
        }
        let existing =
            dot_term_core::directories::find_exact(&model.settings.directory_titles, &path)
                .map(|(_, title)| title)
                .unwrap_or("");
        self.open_form(
            format!("Directory title ({path})"),
            FormKind::DirectoryTitle(path),
            existing,
        );
    }

    pub(crate) fn open_add_directory_title_form(&mut self, model: &Model) {
        let initial = model
            .selected_tab
            .and_then(|id| model.tabs.get(&id))
            .and_then(|tab| {
                dot_term_core::directories::canonical_key(
                    &tab.cwd,
                    tab.home.as_deref().or(model.home.as_deref()),
                )
            })
            .unwrap_or_default();
        self.open_form("Directory path", FormKind::AddDirectoryPath, &initial);
    }

    pub(crate) fn open_host_glyph_menu(&mut self, model: &Model, host: String) {
        if host.is_empty() {
            return;
        }
        let owned = model.is_host_glyph_owned(&host);
        let current = dot_term_core::hosts::lookup_entry(&model.settings.host_glyphs, &host, "");
        let key = current
            .map(|(matched, _)| matched.to_owned())
            .unwrap_or(host);
        let glyph = current.map(|(_, glyph)| glyph);
        let mut icon_item =
            MenuItem::new("icon", "Edit icon", Action::EditHostGlyphIcon(key.clone()))
                .enabled(!owned);
        icon_item.hint = glyph
            .and_then(|g| g.icon.clone())
            .unwrap_or_else(|| "Auto".into());
        let mut color_item = MenuItem::new(
            "color",
            "Edit color",
            Action::EditHostGlyphColor(key.clone()),
        )
        .enabled(!owned);
        color_item.hint = glyph
            .and_then(|g| g.color.clone())
            .unwrap_or_else(|| "Auto".into());
        let reset_item = MenuItem::new(
            "reset",
            "Reset to default",
            Action::Domain(Intent::SetHostGlyph {
                host: key.clone(),
                icon: None,
                color: None,
            }),
        )
        .enabled(!owned && glyph.is_some_and(|g| !g.is_empty()));
        self.push_menu(
            format!("Host glyph ({key})"),
            vec![icon_item, color_item, reset_item],
        );
    }

    pub(crate) fn open_host_glyph_icon_form(&mut self, model: &Model, host: String) {
        if model.is_host_glyph_owned(&host) {
            return;
        }
        let current = dot_term_core::hosts::lookup(&model.settings.host_glyphs, &host, "")
            .and_then(|g| g.icon.as_deref())
            .unwrap_or("");
        self.open_form(
            format!("Host icon ({host})"),
            FormKind::HostGlyphIcon(host),
            current,
        );
    }

    pub(crate) fn open_host_glyph_color_form(&mut self, model: &Model, host: String) {
        if model.is_host_glyph_owned(&host) {
            return;
        }
        let current = dot_term_core::hosts::lookup(&model.settings.host_glyphs, &host, "")
            .and_then(|g| g.color.as_deref())
            .unwrap_or("");
        let fallback = host_default_color(model, &self.theme, &host);
        self.open_color_form(
            &format!("Host color ({host})"),
            FormKind::HostGlyphColor(host),
            current,
            None,
            fallback,
        );
    }

    pub(crate) fn close_tab(&mut self, model: &Model, id: TabId, intents: &mut Vec<UiIntent>) {
        if !EntityRef::Tab(id).exists(model) {
            return;
        }
        if model.settings.confirm_close {
            intents.push(UiIntent::Host(HostAction::CloseTab(id)));
            self.dismiss();
        } else {
            self.run_action(model, Action::Domain(Intent::CloseTab(id)), intents);
        }
    }
}

pub(crate) fn host_default_color(
    model: &Model,
    theme: &crate::theme::Theme,
    host: &str,
) -> ratatui::style::Color {
    for tab in model.tabs.values() {
        for pane in &tab.panes {
            if dot_term_core::hosts::match_rank(host, &pane.host, &tab.domain).is_some() {
                return theme
                    .host(pane.remote, &pane.os)
                    .unwrap_or_else(|| theme.tab_text());
            }
        }
        if dot_term_core::hosts::match_rank(host, &tab.host, &tab.domain).is_some() {
            return theme
                .host(tab.remote, &tab.os)
                .unwrap_or_else(|| theme.tab_text());
        }
    }
    theme.host(true, "").unwrap_or(theme.accent)
}

pub(crate) fn toggle_rail(model: &Model) -> Intent {
    Intent::SetRail(if model.settings.rail == RailMode::Expanded {
        RailMode::Hidden
    } else {
        RailMode::Expanded
    })
}

pub(crate) fn reset_settings() -> Action {
    Action::Confirm {
        label: "Reset saved settings?".into(),
        action: Box::new(Action::Domain(Intent::ResetSettings)),
    }
}
