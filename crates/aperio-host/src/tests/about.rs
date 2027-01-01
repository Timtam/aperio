use super::*;

/// The libraries stand by their names, and each licence is asked for by the place in that list.
#[test]
fn the_libraries_of_the_app_are_told() {
    let (_dir, host) = open_host();
    let about = host.ask("about", json!({})).unwrap();
    assert_eq!(about["core"], cal_core::VERSION);
    let a = json!({ "title": "A", "licence": "X", "source": "s" });
    let b = json!({ "title": "b 2", "licence": "MIT", "source": null });
    assert_eq!(about["libraries"], json!([a, b]));
    let licence = |at: usize| host.ask("library_licence", json!({ "at": at })).unwrap();
    assert_eq!(licence(0), "two\n\none");
    assert_eq!(licence(1), "one");
    assert_eq!(licence(2), Value::Null);
}
