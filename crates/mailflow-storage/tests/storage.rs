use std::collections::HashSet;
use std::hash::{DefaultHasher, Hash, Hasher};

use mailflow_core::{
    ConversationFilter, ConversationPatch, ConversationQuery, Density, InviteResponse, Lang,
    Language, ListView, Palette, Settings, Theme,
};
use mailflow_storage::synthetic::seed;
use mailflow_storage::{SeedConfig, Store};

const NOW: i64 = 1_797_600_000;

fn find(text: &str, limit: u32) -> mailflow_core::SearchQuery {
    mailflow_core::SearchQuery {
        text: text.into(),
        limit,
        ..Default::default()
    }
}

fn cfg(messages: u32, seed_value: u64) -> SeedConfig {
    SeedConfig {
        seed: seed_value,
        accounts: 3,
        messages,
        now: NOW,
        tz_offset_min: -180,
    }
}

fn seeded(messages: u32) -> Store {
    let mut s = Store::open_in_memory().unwrap();
    seed(&mut s, &cfg(messages, 7)).unwrap();
    s
}

fn all_conversations(
    s: &Store,
    filter: ConversationFilter,
    folder_id: Option<i64>,
    page: u32,
) -> Vec<i64> {
    let mut out = Vec::new();
    let mut cursor = None;
    loop {
        let p = s
            .conversations_list(&ConversationQuery {
                cursor,
                filter,
                folder_id,
                account_id: None,
                mailbox_id: None,
                limit: page,
            })
            .unwrap();
        out.extend(p.items.iter().map(|c| c.id));
        match p.next_cursor {
            Some(c) => cursor = Some(c),
            None => return out,
        }
    }
}

fn digest(s: &Store) -> u64 {
    let mut h = DefaultHasher::new();
    let mut cursor = None;
    loop {
        let p = s
            .conversations_list(&ConversationQuery {
                cursor,
                limit: 100,
                ..Default::default()
            })
            .unwrap();
        for c in &p.items {
            format!("{c:?}").hash(&mut h);
            let msgs = s.messages_page(c.id, None, 100).unwrap();
            format!("{:?}", msgs.items).hash(&mut h);
        }
        match p.next_cursor {
            Some(c) => cursor = Some(c),
            None => break,
        }
    }
    h.finish()
}

#[test]
fn migrations_are_idempotent() {
    let dir = std::env::temp_dir().join(format!("mailflow-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("m.sqlite3");
    let _ = std::fs::remove_file(&path);
    assert_eq!(Store::open(&path).unwrap().schema_version().unwrap(), 18);
    assert_eq!(Store::open(&path).unwrap().schema_version().unwrap(), 18);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn generation_is_deterministic() {
    let a = seeded(3_000);
    let b = seeded(3_000);
    assert_eq!(digest(&a), digest(&b));
    let mut c = Store::open_in_memory().unwrap();
    seed(&mut c, &cfg(3_000, 8)).unwrap();
    assert_ne!(digest(&a), digest(&c));
}

#[test]
fn seed_counts_and_refuses_second_run() {
    let mut s = Store::open_in_memory().unwrap();
    let r = seed(&mut s, &cfg(5_000, 1)).unwrap();
    let info = s.dataset_info().unwrap();
    assert!(info.synthetic);
    assert_eq!(info.messages, 5_000);
    assert_eq!(info.conversations, r.conversations);
    assert_eq!(info.accounts, 3);
    assert!(info.invites > 0);
    assert_eq!(s.conversation_get(1).unwrap().msg_count, 500);
    assert!(seed(&mut s, &cfg(10, 1)).is_err());
}

#[test]
fn pagination_covers_everything_once_in_order() {
    let s = seeded(4_000);
    let ids = all_conversations(&s, ConversationFilter::All, None, 37);
    let total = s.dataset_info().unwrap().conversations as usize;
    assert_eq!(ids.len(), total);
    assert_eq!(ids.iter().collect::<HashSet<_>>().len(), total);

    let mut cursor = None;
    let mut last = (i64::MAX, i64::MAX);
    loop {
        let p = s
            .conversations_list(&ConversationQuery {
                cursor,
                limit: 50,
                ..Default::default()
            })
            .unwrap();
        for c in &p.items {
            assert!((c.last_at, c.id) < last, "ordem decrescente");
            last = (c.last_at, c.id);
        }
        match p.next_cursor {
            Some(c) => cursor = Some(c),
            None => break,
        }
    }
}

#[test]
fn filters_and_folders() {
    let s = seeded(4_000);
    for id in all_conversations(&s, ConversationFilter::Unread, None, 100) {
        assert!(s.conversation_get(id).unwrap().unread > 0);
    }
    for id in all_conversations(&s, ConversationFilter::Attachment, None, 100) {
        assert!(s.conversation_get(id).unwrap().has_attachment);
    }
    // "Projetos" (1) inclui a subpasta "Aurora" (2).
    let projetos: HashSet<i64> = all_conversations(&s, ConversationFilter::All, Some(1), 100)
        .into_iter()
        .collect();
    let aurora: HashSet<i64> = all_conversations(&s, ConversationFilter::All, Some(2), 100)
        .into_iter()
        .collect();
    assert!(aurora.contains(&1));
    assert!(aurora.is_subset(&projetos));
}

#[test]
fn messages_page_walks_the_big_conversation() {
    let s = seeded(2_000);
    let mut seen = HashSet::new();
    let mut cursor: Option<String> = None;
    let mut last = (i64::MAX, i64::MAX);
    loop {
        let p = s.messages_page(1, cursor.as_deref(), 60).unwrap();
        for m in &p.items {
            assert!((m.sent_at, m.id) < last);
            last = (m.sent_at, m.id);
            assert!(seen.insert(m.id));
        }
        match p.next_cursor {
            Some(c) => cursor = Some(c),
            None => break,
        }
    }
    assert_eq!(seen.len(), 500);
}

#[test]
fn invalid_cursor_is_rejected() {
    let s = seeded(1_000);
    let q = ConversationQuery {
        cursor: Some("bogus".into()),
        limit: 10,
        ..Default::default()
    };
    assert_eq!(
        s.conversations_list(&q).unwrap_err().code(),
        "invalid_input"
    );
    assert_eq!(
        s.messages_page(1, Some("c1.x.y"), 10).unwrap_err().code(),
        "invalid_input"
    );
}

#[test]
fn search_finds_titles_ignoring_case_and_accents() {
    let s = seeded(3_000);
    let hits = s.search(&find("AURORA projeto", 50)).unwrap();
    assert!(!hits.items.is_empty());
    assert!(hits.items.iter().all(|h| h.conversation_id == 1));
    assert!(hits.next_cursor.is_some(), "conversa 1 tem 500 mensagens");

    let with = s.search(&find("revisão", 50)).unwrap().items.len();
    let without = s.search(&find("revisao", 50)).unwrap().items.len();
    assert_eq!(with, without);
    assert!(with > 0);

    assert!(s.search(&find("", 10)).unwrap().items.is_empty());
    assert!(s.search(&find("\"); DROP TABLE messages; --", 10)).is_ok());
    assert!(s.search(&find(&"a".repeat(201), 10)).is_err());
}

#[test]
fn folder_rules() {
    let mut s = seeded(1_000);
    let f = s.folder_create("  Fornecedores ", None).unwrap();
    assert_eq!(f.name, "Fornecedores");
    assert!(
        s.folder_create("fornecedores", None).is_err(),
        "nome repetido no mesmo nível"
    );
    assert!(
        s.folder_create("Fornecedores", Some(1)).is_ok(),
        "mesmo nome em outro nível"
    );
    assert!(s.folder_create("x", Some(9_999)).is_err());
    assert!(s.folder_create(&"x".repeat(81), None).is_err());
    let r = s.folder_rename(f.id, "Parceiros").unwrap();
    assert_eq!(r.name, "Parceiros");
    assert!(s.folder_rename(f.id, "Clientes").is_err());
    assert!(
        s.folders_list()
            .unwrap()
            .iter()
            .any(|f| f.name == "Parceiros")
    );

    // Excluir leva as subpastas e solta as conversas.
    let sub = s.folder_create("Norte", Some(f.id)).unwrap();
    let c = s
        .conversations_list(&ConversationQuery {
            limit: 1,
            ..Default::default()
        })
        .unwrap()
        .items
        .remove(0);
    let into = |id| mailflow_core::ConversationPatch {
        folder_id: Some(Some(id)),
        ..Default::default()
    };
    s.conversation_update(c.id, &into(sub.id)).unwrap();
    assert_eq!(s.folder_delete(f.id).unwrap(), (2, 1));
    assert_eq!(s.conversation_get(c.id).unwrap().folder_id, None);
    assert!(s.folder_delete(f.id).is_err());
    assert!(s.folders_list().unwrap().iter().all(|x| x.id != sub.id));
}

#[test]
fn invites_range_and_response() {
    let s = seeded(3_000);
    let list = s
        .invites_range(NOW - 30 * 86_400, NOW + 30 * 86_400)
        .unwrap();
    assert!(!list.is_empty());
    let inv = &list[0];
    let msgs = s.messages_page(inv.conversation_id, None, 100).unwrap();
    assert!(
        msgs.items
            .iter()
            .any(|m| m.invite.as_ref().map(|i| i.id) == Some(inv.id))
    );

    let updated = s
        .invite_respond(inv.id, Some(InviteResponse::Declined))
        .unwrap();
    assert_eq!(updated.my_response, Some(InviteResponse::Declined));
    assert_eq!(s.invite_respond(inv.id, None).unwrap().my_response, None);
    assert!(s.invite_respond(999_999, None).is_err());
    assert!(s.invites_range(NOW, NOW).is_err());
    assert!(s.invites_range(NOW, NOW + 200 * 86_400).is_err());
}

#[test]
fn settings_roundtrip() {
    let s = Store::open_in_memory().unwrap();
    assert_eq!(s.settings_get().unwrap(), Settings::default());
    let want = Settings {
        theme: Theme::Dark,
        palette: Palette::Pine,
        language: Language::Es,
        lang: Lang::Es,
        density: Density::Compact,
        rail_collapsed: true,
        context_open: true,
        list_width: 480,
        check_updates: true,
        list: ListView {
            filter: ConversationFilter::Unread,
            ..ListView::default()
        },
    };
    assert_eq!(s.settings_update(&want).unwrap(), want);
    assert_eq!(s.settings_get().unwrap(), want);
    for (asked, kept) in [
        (10, 84),
        (84, 84),
        (171, 84),
        (172, 260),
        (9_999, 720),
        (0, 0),
    ] {
        let w = Settings {
            list_width: asked,
            ..want.clone()
        };
        s.settings_update(&w).unwrap();
        assert_eq!(s.settings_get().unwrap().list_width, kept);
    }
}

/// O último filtro volta ao reabrir; o que deixou de existir é esquecido.
#[test]
fn list_view_is_remembered_and_forgets_what_is_gone() {
    let s = seeded(2_000);
    let folder = s.folder_create("Obras", None).unwrap();
    let account = s.accounts_list().unwrap()[0].id;
    let list = ListView {
        filter: ConversationFilter::FollowUp,
        account_id: Some(account),
        folder_id: Some(folder.id),
        mailbox_id: None,
    };
    let want = Settings {
        list,
        ..Settings::default()
    };
    assert_eq!(s.settings_update(&want).unwrap().list, list);
    let gone = Settings {
        list: ListView {
            folder_id: Some(999_999),
            mailbox_id: Some(999_999),
            ..list
        },
        ..Settings::default()
    };
    let kept = s.settings_update(&gone).unwrap().list;
    assert_eq!((kept.folder_id, kept.mailbox_id), (None, None));
    assert_eq!(kept.filter, ConversationFilter::FollowUp);
}

/// Cada contagem do menu é o tamanho da lista daquele filtro, e a busca
/// respeita o filtro em uso.
#[test]
fn filter_counts_match_the_lists_and_search_obeys_the_filter() {
    let s = seeded(2_000);
    let account = s.accounts_list().unwrap()[0].id;
    for account_id in [None, Some(account)] {
        let base = ConversationQuery {
            account_id,
            limit: 200,
            ..Default::default()
        };
        let c = s.filter_counts(&base).unwrap();
        for (filter, n) in [
            (ConversationFilter::Unread, c.unread),
            (ConversationFilter::Pinned, c.pinned),
            (ConversationFilter::FollowUp, c.follow_up),
            (ConversationFilter::Attachment, c.attachment),
        ] {
            let mut q = ConversationQuery {
                filter,
                ..base.clone()
            };
            let mut ids = std::collections::HashSet::new();
            loop {
                let page = s.conversations_list(&q).unwrap();
                ids.extend(page.items.iter().map(|c| c.id));
                q.cursor = page.next_cursor;
                if q.cursor.is_none() {
                    break;
                }
            }
            assert_eq!(ids.len(), n as usize, "{filter:?}");
            if account_id.is_none() {
                let hits = s
                    .search(&mailflow_core::SearchQuery {
                        filter,
                        ..find("a", 100)
                    })
                    .unwrap();
                assert!(hits.items.iter().all(|h| ids.contains(&h.conversation_id)));
            }
        }
    }
}

#[test]
fn conversation_actions_are_local_and_undoable() {
    let s = seeded(2_000);
    let before = s.conversation_get(1).unwrap();
    let target = s
        .folders_list()
        .unwrap()
        .into_iter()
        .find(|f| f.name == "Clientes")
        .unwrap()
        .id;
    let imap = s
        .folders_list()
        .unwrap()
        .into_iter()
        .find(|f| f.kind == mailflow_core::FolderKind::Imap)
        .unwrap()
        .id;
    let moved = s
        .conversation_update(
            1,
            &ConversationPatch {
                pinned: Some(!before.pinned),
                folder_id: Some(Some(target)),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(moved.folder_id, Some(target));
    assert_eq!(moved.pinned, !before.pinned);
    assert_eq!(moved.follow_up, before.follow_up);
    assert_eq!(moved.unread, before.unread);
    assert!(all_conversations(&s, ConversationFilter::All, Some(target), 50).contains(&1));
    // Desfazer: volta ao que era, inclusive "sem pasta".
    let back = s
        .conversation_update(
            1,
            &ConversationPatch {
                pinned: Some(before.pinned),
                folder_id: Some(None),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!((back.pinned, back.folder_id), (before.pinned, None));
    // Pasta do servidor, pasta e conversa inexistentes: nada muda.
    let into = |f| ConversationPatch {
        folder_id: Some(Some(f)),
        ..Default::default()
    };
    assert!(s.conversation_update(1, &into(imap)).is_err());
    assert!(s.conversation_update(1, &into(9_999)).is_err());
    assert!(s.conversation_update(9_999_999, &into(target)).is_err());

    // Em lote: a que sumiu é pulada; pasta inválida não muda nenhuma.
    assert!(s.conversations_update(&[2, 3], &into(imap)).is_err());
    let kept = [2, 3].map(|i| s.conversation_get(i).unwrap().folder_id);
    s.conversations_update(&[2, 9_999_999, 3], &into(target))
        .unwrap();
    let q = |filter, folder_id| ConversationQuery {
        filter,
        folder_id,
        limit: 1,
        ..Default::default()
    };
    let ids = s
        .conversation_ids(&q(ConversationFilter::All, Some(target)))
        .unwrap();
    assert_eq!(
        ids,
        all_conversations(&s, ConversationFilter::All, Some(target), 50)
    );
    assert!(ids.contains(&2) && ids.contains(&3));
    for (i, folder_id) in [2, 3].into_iter().zip(kept) {
        let p = ConversationPatch {
            folder_id: Some(folder_id.filter(|f| *f != imap)),
            ..Default::default()
        };
        s.conversations_update(&[i], &p).unwrap();
    }
    assert_eq!(s.conversation_get(1).unwrap().folder_id, None);
}

#[test]
fn unread_badge_matches_the_unread_filter() {
    let s = seeded(3_000);
    let (mut n, mut cursor) = (0, None);
    loop {
        let p = s
            .conversations_list(&ConversationQuery {
                cursor,
                limit: 100,
                filter: ConversationFilter::Unread,
                ..Default::default()
            })
            .unwrap();
        n += p.items.len() as u32;
        match p.next_cursor {
            Some(c) => cursor = Some(c),
            None => break,
        }
    }
    assert!(n > 0);
    assert_eq!(s.unread_conversations().unwrap(), n);
}

#[test]
fn nested_folders_show_what_is_below() {
    let s = seeded(3_000);
    let mut parent = None;
    let ids: Vec<i64> = (1..=5)
        .map(|n| {
            let f = s.folder_create(&format!("Nível {n}"), parent).unwrap();
            parent = Some(f.id);
            f.id
        })
        .collect();
    assert!(s.folder_create("Nível 6", parent).is_err(), "limite");
    s.conversation_update(
        1,
        &ConversationPatch {
            folder_id: Some(Some(ids[3])),
            ..Default::default()
        },
    )
    .unwrap();
    let list = |folder: i64| -> Vec<i64> {
        s.conversations_list(&ConversationQuery {
            folder_id: Some(folder),
            limit: 10,
            ..Default::default()
        })
        .unwrap()
        .items
        .iter()
        .map(|c| c.id)
        .collect()
    };
    for id in &ids[..4] {
        assert_eq!(list(*id), vec![1]);
    }
    assert!(list(ids[4]).is_empty());
}
