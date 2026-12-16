//! ARM resource IDs: their type, names, resource group and parent.

use std::collections::BTreeSet;

/// A parsed ARM resource ID.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResourceId {
    /// Lower-cased: ARM IDs are case-insensitive.
    pub key: String,
    /// The full resource type, `Microsoft.Network/virtualNetworks/subnets` for a subnet.
    pub resource_type: String,
    /// The resource's own name segments, `vnet/subnet` for a child.
    pub names: Vec<String>,
    /// The key of its resource group, if it is in one.
    pub resource_group: Option<String>,
    /// The key of the resource it is a child or an extension of, else its resource group's.
    pub parent: Option<String>,
}

/// One `providers/<namespace>/<type>/<name>[/<type>/<name>…]` block: its start segment, namespace and type/name pairs.
type Block<'a> = (usize, &'a str, Vec<(&'a str, &'a str)>);

/// The resource ID `id` names, `None` when it isn't one: `/subscriptions/<id>[/resourceGroups/<name>]` followed by one
/// or more `providers/<namespace>/<type>/<name>[/<type>/<name>…]` blocks (an extension resource repeats them), or a
/// resource group's own ID.
pub fn parse_id(id: &str) -> Option<ResourceId> {
    let segments: Vec<&str> = id.trim_end_matches('/').split('/').collect();
    if segments.first() != Some(&"") || !segments.get(1)?.eq_ignore_ascii_case("subscriptions") {
        return None;
    }
    let subscription = *segments.get(2)?;
    if subscription.is_empty() {
        return None;
    }
    let key = |n: usize| segments[..n].join("/").to_lowercase();
    let mut i = 3;
    let mut resource_group = None;
    if segments.get(i).is_some_and(|s| s.eq_ignore_ascii_case("resourceGroups")) {
        resource_group = Some(key(i + 2));
        let name = segments.get(i + 1).filter(|s| !s.is_empty())?;
        i += 2;
        if i == segments.len() {
            return Some(ResourceId {
                key: key(i),
                resource_type: "Microsoft.Resources/resourceGroups".into(),
                names: vec![(*name).into()],
                resource_group: None,
                parent: None,
            });
        }
    }
    let blocks = provider_blocks(&segments, i)?;
    let (start, namespace, pairs) = blocks.last()?;
    let resource_type = std::iter::once(*namespace)
        .chain(pairs.iter().map(|(t, _)| *t))
        .collect::<Vec<_>>()
        .join("/");
    let parent = if pairs.len() > 1 {
        Some(key(segments.len() - 2))
    } else if blocks.len() > 1 {
        Some(key(*start))
    } else {
        resource_group.clone()
    };
    Some(ResourceId {
        key: key(segments.len()),
        resource_type,
        names: pairs.iter().map(|(_, n)| (*n).to_owned()).collect(),
        resource_group,
        parent,
    })
}

/// Provider blocks from segment `i` on, repeated for extension resources.
fn provider_blocks<'a>(segments: &[&'a str], mut i: usize) -> Option<Vec<Block<'a>>> {
    let mut blocks = vec![];
    while i < segments.len() {
        if !segments[i].eq_ignore_ascii_case("providers") {
            return None;
        }
        let start = i;
        let namespace = *segments.get(i + 1)?;
        i += 2;
        let mut pairs = vec![];
        while i + 1 < segments.len() && !segments[i].eq_ignore_ascii_case("providers") {
            if segments[i].is_empty() || segments[i + 1].is_empty() {
                return None;
            }
            pairs.push((segments[i], segments[i + 1]));
            i += 2;
        }
        if pairs.is_empty() || (i < segments.len() && !segments[i].eq_ignore_ascii_case("providers")) {
            return None;
        }
        blocks.push((start, namespace, pairs));
    }
    Some(blocks)
}

/// Whether the resource keyed `ancestor` contains the one keyed `key`: `key` extends it by at least one segment.
pub fn is_ancestor(ancestor: &str, key: &str) -> bool {
    key.starts_with(ancestor) && key.as_bytes().get(ancestor.len()) == Some(&b'/')
}

/// The keys of every resource that contains the one keyed `key`, through its resource group.
pub fn ancestors(key: &str) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    let mut next = parse_id(key).and_then(|i| i.parent);
    while let Some(p) = next {
        next = parse_id(&p).and_then(|i| i.parent);
        found.insert(p);
    }
    found
}
