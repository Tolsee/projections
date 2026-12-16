//! The entities a workflow, and a group of them, draw.

use crate::lock::LockStatus;
use crate::settings::limits_data;
use crate::workflow::Workflow;
use serde_json::{Map, Value, json};

impl Workflow {
    /// Its entity: `workflow:<path>`, with everything the passes read as data. One whose front matter can't be read
    /// shows only its path, its findings and its group.
    pub fn entity(&self) -> Value {
        let path = self.path.as_str();
        let mut data = Map::new();
        let mut evidence = vec![json!({"kind": "gh-aw-workflow", "source": path})];
        if self.invalid.is_none() {
            data = self.described();
            for import in self.imports.iter().filter(|import| import.front.is_some()) {
                evidence.push(json!({"kind": "gh-aw-import", "source": import.resolved}));
            }
            if let Some(lock) = self.lock.as_ref().filter(|lock| lock.status != LockStatus::Missing) {
                evidence.push(json!({"kind": "gh-aw-lock", "source": lock.path}));
            }
        }
        let lock_findings = self.lock.iter().flat_map(|lock| &lock.findings);
        data.insert("path".into(), json!(path));
        data.insert("findings".into(), json!(lock_findings.chain(&self.findings).collect::<Vec<_>>()));
        if let Some(group) = &self.group {
            data.insert("group".into(), json!(group));
        }
        for (field, value) in &self.data {
            data.insert(field.clone(), value.clone());
        }
        json!({
            "id": format!("workflow:{path}"), "kind": "workflow", "label": self.label(), "confidence": "authoritative",
            "data": data, "evidence": evidence,
        })
    }

    /// What a workflow whose front matter is read shows, beside its path, findings and group.
    fn described(&self) -> Map<String, Value> {
        let mut data = self.capabilities.data();
        let text = |field: &str| self.text(field).map_or(Value::Null, |text| json!(text));
        data.insert("name".into(), text("name"));
        data.insert("description".into(), text("description"));
        data.insert("engine".into(), self.engine.data());
        data.insert(
            "triggers".into(),
            json!(self.triggers.iter().map(|trigger| trigger.data()).collect::<Vec<_>>()),
        );
        data.insert("activation".into(), self.activation.data());
        data.insert("permissions".into(), self.permissions.clone());
        data.insert("safeOutputs".into(), self.safe_outputs.data());
        data.insert("secrets".into(), json!(self.secrets));
        data.insert(
            "imports".into(),
            json!(self.imports.iter().map(|import| import.data()).collect::<Vec<_>>()),
        );
        data.insert(
            "skills".into(),
            json!(self.skills.iter().map(|skill| skill.data()).collect::<Vec<_>>()),
        );
        data.insert("limits".into(), limits_data(&self.limits));
        data.insert("custom".into(), self.custom.clone());
        data.insert("concurrency".into(), self.concurrency.clone());
        data.insert("strict".into(), json!(self.strict));
        data.insert("lock".into(), self.lock.as_ref().map_or(Value::Null, |lock| lock.data()));
        data.insert("unrecognized".into(), json!(self.unrecognized));
        data.insert("unrecognizedValues".into(), json!(self.unrecognized_values));
        data.insert("deprecated".into(), json!(self.deprecated));
        data
    }
}

/// A group's entity: `group:<name>`, listing its workflows by name, sorted.
pub fn group_entity(group: &str, mut workflows: Vec<&str>) -> Value {
    workflows.sort();
    json!({
        "id": format!("group:{group}"), "kind": "group", "label": group, "confidence": "authoritative",
        "data": {"workflows": workflows},
    })
}
