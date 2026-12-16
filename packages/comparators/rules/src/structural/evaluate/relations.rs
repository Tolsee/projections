//! How a generated message says what relates two entities: the relationship kind's verb, as people say it (`depends
//! on`, `imports`), so a violation reads as a sentence, with what the kind adds (`in development`) after its target.
//! A kind this table doesn't know is named as it is: `is related to `b` by `calls-into``.

use super::code;

/// The relationship kinds built-in extractors write, and how people say them: each kind's verb, and what it adds
/// after the target.
const RELATIONS: &[(&str, &str, &str)] = &[
    ("dependencies", "depends on", ""),
    ("depends", "depends on", ""),
    ("depends-on", "depends on", ""),
    ("depends_on", "depends on", ""),
    ("dependsOn", "depends on", ""),
    ("dependency", "depends on", ""),
    ("requires", "requires", ""),
    ("devDependencies", "depends on", " in development"),
    ("dev-dependencies", "depends on", " in development"),
    ("peerDependencies", "depends on", " as a peer"),
    ("optionalDependencies", "optionally depends on", ""),
    ("build-dependencies", "depends on", " to build"),
    ("imports", "imports", ""),
    ("import", "imports", ""),
    ("calls", "calls", ""),
    ("invokes", "invokes", ""),
    ("uses", "uses", ""),
    ("references", "references", ""),
    ("contains", "contains", ""),
    ("extends", "extends", ""),
    ("implements", "implements", ""),
    ("injects", "injects", ""),
    ("reads", "reads", ""),
    ("writes", "writes to", ""),
];

/// A kind's verb and what it adds after the target, when the table knows it.
fn known(kind: &str) -> Option<(&'static str, &'static str)> {
    RELATIONS
        .iter()
        .find(|(name, _, _)| *name == kind)
        .map(|(_, verb, qualifier)| (*verb, *qualifier))
}

/// `source` related to `target` by the relationships of `kinds` (sorted, distinct), as a clause: `` `a` depends on `b`
/// `` with what the kind adds after `suffix` (such as ` directly`). Kinds that say the same verb are one; kinds that
/// say different things, or one this table doesn't know, are named.
pub(super) fn clause(source: &str, target: &str, kinds: &[&str], suffix: &str) -> String {
    let relations: Vec<Option<(&str, &str)>> = kinds.iter().map(|kind| known(kind)).collect();
    let verbs: Vec<&str> = relations.iter().flatten().map(|(verb, _)| *verb).collect();
    let same = relations.iter().all(Option::is_some) && verbs.windows(2).all(|pair| pair[0] == pair[1]);
    match (same, verbs.first()) {
        (true, Some(verb)) => {
            // Several kinds that share a verb (a dependency in production and in development) say it plainly.
            let qualifier = match relations.as_slice() {
                [Some((_, qualifier))] => *qualifier,
                _ => "",
            };
            format!("{source} {verb} {target}{suffix}{qualifier}")
        }
        _ => {
            let named: Vec<String> = kinds.iter().map(|kind| code(kind)).collect();
            format!("{source} is related to {target}{suffix} by {}", super::and_list(&named))
        }
    }
}

/// A rule's description as the sentence that explains a violation, ending as a sentence does.
pub(super) fn explanation(description: &str) -> String {
    let text = description.trim();
    if text.ends_with(['.', '!', '?']) {
        text.to_owned()
    } else {
        format!("{text}.")
    }
}

#[cfg(test)]
mod tests {
    use super::{clause, explanation};

    #[test]
    fn a_relation_reads_with_its_kinds_verb_or_names_kinds_it_cannot_say() {
        assert_eq!(clause("`a`", "`b`", &["dependencies"], " directly"), "`a` depends on `b` directly");
        assert_eq!(
            clause("`a`", "`b`", &["devDependencies"], " directly"),
            "`a` depends on `b` directly in development"
        );
        // Kinds that share a verb say it once, plainly.
        assert_eq!(clause("`a`", "`b`", &["dependencies", "devDependencies"], ""), "`a` depends on `b`");
        // Kinds that say different things, or one without a verb, are named.
        assert_eq!(
            clause("`a`", "`b`", &["calls", "imports"], ""),
            "`a` is related to `b` by `calls` and `imports`"
        );
        assert_eq!(
            clause("`a`", "`b`", &["wires"], " directly"),
            "`a` is related to `b` directly by `wires`"
        );
        assert_eq!(explanation(" Layers "), "Layers.");
        assert_eq!(explanation("Why?"), "Why?");
    }
}
