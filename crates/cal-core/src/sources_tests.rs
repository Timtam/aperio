use super::*;

fn account(id: &str, display_name: &str) -> AccountOfSources {
    AccountOfSources {
        id: id.into(),
        display_name: display_name.into(),
        holds_data: true,
    }
}

/// A source named as its id.
fn row(account_id: &str, id: &str, shown: bool) -> SourceRow {
    SourceRow {
        id: id.into(),
        account_id: account_id.into(),
        name: id.into(),
        parent_id: None,
        shown,
    }
}

fn below(parent: &str, row: SourceRow) -> SourceRow {
    SourceRow {
        parent_id: Some(parent.into()),
        ..row
    }
}

fn german(accounts: Vec<AccountOfSources>) -> SourceRows {
    SourceRows {
        accounts,
        language: "de-DE".into(),
        ..SourceRows::default()
    }
}

/// `a(b c(d))`: what stands below what.
fn drawn(sources: &[Source]) -> String {
    let one = |source: &Source| match source.sources.is_empty() {
        true => source.id.clone(),
        false => format!("{}({})", source.id, drawn(&source.sources)),
    };
    sources.iter().map(one).collect::<Vec<_>>().join(" ")
}

fn lists(rows: Vec<SourceRow>) -> String {
    let rows = SourceRows {
        task_lists: rows,
        ..german(vec![account("v", "Vikunja")])
    };
    drawn(&source_tree(&rows)[0].sections[0].sources)
}

fn ids(tree: &[AccountSources]) -> Vec<&str> {
    tree.iter().map(|account| account.id.as_str()).collect()
}

#[test]
fn the_local_account_comes_first_and_the_others_by_name() {
    let tree = source_tree(&german(vec![
        account("b", "zuhause"),
        account("a", "Österreich"),
        account("local", "Zzz"),
        account("c", "Privat"),
    ]));
    assert_eq!(ids(&tree), ["local", "a", "c", "b"]);
}

#[test]
fn an_account_has_a_section_for_each_kind_it_has_sources_of() {
    let rows = SourceRows {
        calendars: vec![row("b", "Work", false), row("b", "home", true)],
        contact_lists: vec![row("b", "Book", true)],
        ..german(vec![account("a", "A"), account("b", "B")])
    };
    let tree = source_tree(&rows);
    assert_eq!(ids(&tree), ["a", "b"]);
    assert_eq!(
        (tree[0].sections.len(), tree[0].shown),
        (0, HowMuchShown::None)
    );
    let of = |section: &SourceSection| (section.kind, drawn(&section.sources), section.shown);
    assert_eq!(
        tree[1].sections.iter().map(of).collect::<Vec<_>>(),
        [
            (
                SourceKind::Calendars,
                "home Work".into(),
                HowMuchShown::Some
            ),
            (SourceKind::Contacts, "Book".into(), HowMuchShown::All),
        ]
    );
    assert_eq!(tree[1].shown, HowMuchShown::Some);
}

/// A WebDAV account is a place for the dataset: a branch of it would never fill. A plugin
/// that is gone says nothing about its account, whose calendars are known all the same.
#[test]
fn an_account_that_holds_no_data_is_left_out() {
    let stores = |id: &str| AccountOfSources {
        holds_data: false,
        ..account(id, id)
    };
    let rows = SourceRows {
        calendars: vec![row("gone", "Work", true)],
        ..german(vec![stores("dav"), stores("gone")])
    };
    assert_eq!(ids(&source_tree(&rows)), ["gone"]);
}

#[test]
fn a_list_stands_below_the_one_it_belongs_to() {
    let all = vec![
        row("v", "p", true),
        below("p", row("v", "z", true)),
        below("p", row("v", "c", true)),
        below("c", row("v", "d", true)),
        row("v", "a", true),
    ];
    assert_eq!(lists(all), "a p(c(d) z)");
    // Its parent is not known here, or is itself.
    let orphans = vec![
        below("missing", row("v", "o", true)),
        below("s", row("v", "s", true)),
    ];
    assert_eq!(lists(orphans), "o s");
    let circle = vec![
        below("b", row("v", "a", true)),
        below("a", row("v", "b", true)),
        row("v", "z", true),
    ];
    assert_eq!(lists(circle), "z a(b)");
}

/// What is shown below a list counts for the section, also where its parent is not shown.
#[test]
fn how_much_is_shown_counts_every_list() {
    let shown = |parent, child| {
        let rows = SourceRows {
            task_lists: vec![row("v", "p", parent), below("p", row("v", "c", child))],
            ..german(vec![account("v", "Vikunja")])
        };
        source_tree(&rows)[0].shown
    };
    assert_eq!(shown(true, true), HowMuchShown::All);
    assert_eq!(shown(false, true), HowMuchShown::Some);
    assert_eq!(shown(true, false), HowMuchShown::Some);
    assert_eq!(shown(false, false), HowMuchShown::None);
}
