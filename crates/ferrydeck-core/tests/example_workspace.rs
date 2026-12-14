//! Keeps `examples/workspace` (linked from the README) valid.

use std::path::Path;

use ferrydeck_core::{Credential, model::resolve_credential, workspace};

#[test]
fn example_workspace_loads() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/workspace");
    let tree = workspace::load(&root).unwrap();
    assert_eq!(tree.connection_count(), 4);

    let dc = tree
        .folders
        .iter()
        .find(|f| f.name == "Datacenter")
        .unwrap();
    let dc01 = dc
        .connections
        .iter()
        .find(|e| e.connection.name == "DC 01")
        .unwrap();
    assert_eq!(
        resolve_credential(&dc01.connection.credential, [&dc.settings, &tree.settings]),
        &Credential::Bitwarden {
            item: "Domain admin".into()
        }
    );
}
