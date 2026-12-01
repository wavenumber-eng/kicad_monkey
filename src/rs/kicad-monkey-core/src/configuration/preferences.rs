//! KiCad preference template merge: object/object recursively merges, otherwise
//! the template replaces the value. Unknown user keys remain untouched.

use serde_json::Value;

pub const PREFERENCE_FILES: [&str; 6] = [
    "kicad_common.json",
    "eeschema.json",
    "pcbnew.json",
    "fpedit.json",
    "pl_editor.json",
    "gerbview.json",
];

pub fn merge(target: &mut Value, template: &Value) -> Result<(), &'static str> {
    let target = target
        .as_object_mut()
        .ok_or("KiCad preferences must be a JSON object")?;
    let template = template
        .as_object()
        .ok_or("KiCad preference template must be a JSON object")?;
    merge_objects(target, template);
    Ok(())
}

fn merge_objects(
    target: &mut serde_json::Map<String, Value>,
    source: &serde_json::Map<String, Value>,
) {
    for (key, value) in source {
        if let (Some(existing), Some(incoming)) = (
            target.get_mut(key).and_then(Value::as_object_mut),
            value.as_object(),
        ) {
            merge_objects(existing, incoming);
        } else {
            target.insert(key.clone(), value.clone());
        }
    }
}
