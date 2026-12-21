---
description: "The objects a repository's Kubernetes manifests declare, and what refers to what (architecture/v0)"
---

# Kubernetes resources — `architecture/v0`

`kubernetes-resources` reads the Kubernetes objects a repository's manifests
declare, and the references between them. It reads files alone, without
`--trust`, unless `helm` names a chart: then it runs the user's own
`helm template`, with trust. It contacts no cluster and downloads nothing.

**This is what the manifests declare, not what a cluster runs.** It is drawn by
the `infrastructure` presentation of the
[graph renderer](../../renderers/graph/README.md), in
[the infrastructure model](../../../docs/models/infrastructure-model.md), with
`metadata.planned: false`, so changes are worded Added, Removed and Modified.

```json
{
  "id": "cluster",
  "title": "Kubernetes resources",
  "extractor": "kubernetes-resources",
  "renderer": "infrastructure",
  "inputs": { "paths": ["deploy/prod/**/*.yaml"] }
}
```

## Inputs

| Input                   | Meaning                                                                                                                                                                                             |
| ----------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `paths`                 | Globs selecting the manifests to read; default every `.yaml` and `.yml` file                                                                                                                        |
| `exclude`               | Globs to skip                                                                                                                                                                                       |
| `renderedManifestsPath` | A file of rendered manifests to read instead, such as `kustomize build` output: a committed one, or one CI writes that `execution.buildOutputs` declares. `paths`, `exclude` and `helm` don't apply |
| `helm`                  | `{chart, values?, releaseName?, namespace?, helmPath?}`: render a chart in the repository with `helm template`. Requires trust. `paths` is read only when it is set too                             |
| `namespace`             | Namespace of the objects that name none, by default `helm.namespace`. Custom resources are left without one                                                                                         |

## What is extracted

- **Objects.** A document, or an item of a `List`, with an `apiVersion` in a
  cluster's API group, a `kind` and a name. Kustomizations, kind and Skaffold
  configuration, kubeconfigs and Backstage catalogs aren't objects. Each is a
  `resource` labelled with its name; its `type` is its group and kind
  (`apps/Deployment`) and its `provider` the group.
- **IDs** are `<group>/<Kind>:<namespace>/<name>` (`apps/Deployment:shop/api`),
  without the group for the core group or the namespace where there is none. The
  API version isn't part of them, so moving from `v1beta1` to `v1` modifies an
  object. Kinds in the retired `extensions` group have the ID they have in the
  group they moved to. Two objects whose names Kubernetes generates from one
  prefix (`generateName: run-`) are `run-*` and `run-*#2`, by position.
- **Namespaces** are `resource-group` boundaries around their objects
  (`Namespace:shop`), whether or not a manifest declares them.
- **Values** are an object's fields by path. An item of a list is keyed by its
  name, key, path or port where that tells all of them apart
  (`spec.template.spec.containers[api].image`), else by position. A list of
  plain values is one value. The order of named items is a value of its own
  where it matters: init containers, variables that refer to one another, and
  every list of a custom resource. `status` and the metadata a cluster writes
  are left out.
- **References** name the fields that make them in `data.attributes`. Those to
  objects no manifest declares are counted in `metadata.unresolvedReferences`.
  The [library README](../kubernetes/README.md#stages) lists them.

## Secrets

A Secret's keys are shown and its values never are, the
`kubectl.kubernetes.io/last-applied-configuration` annotation included. In every
other object, these read `(sensitive value)`:

- a text or number under a secret-sounding name, such as an environment variable
  `DB_PASSWORD`
- a password in a URL
- a secret-sounding setting or flag (`--token=…`, `--token …`, `PASSWORD="…"`),
  in a list of arguments or inside a command

References to variables (`$(DB_PASSWORD)`) are kept. A text of several lines, or
over 240 characters, reads as its size and digest. A secret under an innocent
name, on one line, isn't recognized.

## Helm

[`kubernetes-rendering`](../kubernetes-rendering/README.md) runs
`helm template`, in the examined revision and without a shell. An object's
evidence is the template Helm says it comes from, or `Chart.yaml` when the
revision doesn't hold that template (a packaged dependency's).

The chart is rendered twice. Whatever differs between the two is made up on each
render, such as a certificate or a random password's checksum, and reads
`(differs on every render)`. Volatile data
([the contract](../../../docs/contracts/extractions.md#volatile-data)) isn't
used for it: a declaration applies to every object of a kind, so one chart's
random checksum would hide every real one. Objects whose names are made up can't
be matched; a limitation counts them.

## Skipped files

Files under a Helm chart's `templates` directory aren't read. A selected file
that isn't valid YAML, and an object declared again (the first by path is kept),
are skipped. The extraction's limitations list the first few and count the rest.
Invalid YAML in `renderedManifestsPath` fails the extraction, saying where but
not quoting the file.

## Extending

A team's conventions, such as an owner annotation or what a custom resource
creates, are stages of its own on top of this built-in, in a small custom
extractor: see [Extending](../kubernetes/README.md#extending) in the library's
README.

## Tests

```sh
cargo test -p projections-extractor-kubernetes-resources
```

`tests/fixtures/shop` is a shop's manifests at two revisions; their extractions
are goldens (`PROJECTIONS_UPDATE_GOLDEN=1` rewrites them).
