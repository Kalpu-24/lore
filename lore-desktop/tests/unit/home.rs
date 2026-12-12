// SPDX-FileCopyrightText: 2026 Epic Games, Inc.
// SPDX-License-Identifier: MIT
use eframe::egui;
use lore::interface::LoreFileAction;
use lore_desktop::home::Dialog;
use lore_desktop::home::HomeState;
use lore_desktop::home::Tab;
use lore_desktop::home::card_state;
use lore_desktop::icon::Icon;
use lore_desktop::library::Library;
use lore_desktop::status::FileRow;
use lore_desktop::status::Progress;
use lore_desktop::status::RemoteState;
use lore_desktop::status::RevisionSummary;
use lore_desktop::status::Section;
use lore_desktop::status::StatusMessage;
use lore_desktop::status::StatusModel;

/// A status read whole, listing this many changed files.
fn status(
    remote: RemoteState,
    url: &str,
    pending_merge: Option<String>,
    changed: usize,
) -> StatusModel {
    let mut status = StatusModel::default();
    status.start();
    status.apply(StatusMessage::Remote(Some(url.to_owned())));
    status.apply(StatusMessage::Begin);
    status.apply(StatusMessage::Revision(RevisionSummary {
        repository: String::new(),
        branch: "main".to_owned(),
        revision_number: 1,
        revision: String::new(),
        local: String::new(),
        pushed: None,
        remote,
        pending_merge,
    }));
    for index in 0..changed {
        status.apply(StatusMessage::File(FileRow {
            path: format!("f{index}"),
            from_path: None,
            action: LoreFileAction::Keep,
            size: 1,
            section: Section::Unstaged,
            folder: false,
            resolved: false,
        }));
    }
    status.apply(StatusMessage::Complete(Ok(())));
    status
}

fn icon(status: &StatusModel) -> Option<Icon> {
    card_state(status).map(|(icon, ..)| icon)
}

#[test]
fn a_repository_shows_what_is_in_the_way_then_its_remote_then_its_changes() {
    let url = "lore://h/game";
    assert_eq!(icon(&StatusModel::default()), None);

    let shown = |remote, url, changed| icon(&status(remote, url, None, changed));
    assert_eq!(shown(RemoteState::InSync, url, 0), Some(Icon::CloudCheck));
    assert_eq!(shown(RemoteState::InSync, url, 1), Some(Icon::Pencil));
    assert_eq!(shown(RemoteState::Behind, url, 1), Some(Icon::Down));

    // A repository with no remote reads as unavailable, which is no fault of it.
    assert_eq!(shown(RemoteState::Unavailable, "", 0), Some(Icon::Computer));
    assert_eq!(shown(RemoteState::Unavailable, "", 1), Some(Icon::Pencil));

    let merging = status(RemoteState::InSync, url, Some("abcd".to_owned()), 0);
    assert_eq!(icon(&merging), Some(Icon::Merge));

    // A read that fails outweighs what an earlier one found.
    let mut in_sync = status(RemoteState::InSync, url, None, 0);
    in_sync.start();
    in_sync.apply(StatusMessage::Complete(Err("no".to_owned())));
    assert_eq!(icon(&in_sync), Some(Icon::Warning));
}

#[test]
fn every_list_and_dialog_draws() {
    let mut library = Library::default();
    library.opened("/w/game");
    library.add_remote("Team", "lores://h").unwrap();
    let mut home = HomeState {
        remote: Some(0),
        repositories: vec!["org/game".to_owned()],
        list_progress: Progress::Done,
        ..Default::default()
    };
    let ctx = egui::Context::default();
    lore_desktop::theme::apply(&ctx);
    for tab in [Tab::Local, Tab::Remote] {
        home.tab = tab;
        for dialog in [
            None,
            Some(Dialog::Create),
            Some(Dialog::AddRemote),
            Some(Dialog::Clone("org/game".to_owned())),
        ] {
            home.dialog.clone_from(&dialog);
            let mut action = None;
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                action = home.show(ui, &mut library, None);
            });
            output.textures_delta.clear();
            assert!(!output.shapes.is_empty());
            assert_eq!(action, None);
            assert_eq!(home.dialog, dialog);
        }
    }
    // The path holds no working tree, so nothing was started to read it.
    assert!(home.cards["/w/game"].missing);
    assert!(!home.cards["/w/game"].status.is_running());
    assert_eq!(library.recent, ["/w/game"]);
}
