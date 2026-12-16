# Kubernetes resources

This extractor reads the Kubernetes objects your manifests declare and draws
them by namespace, joined by what refers to what: Ingresses to Services,
Services to the workloads they select, workloads to their configuration,
autoscalers to what they scale, and role bindings to their roles. Compared
across a pull request, it shows which resources change, which fields changed on
each, and which connections appear or break.

**It shows what the manifests declare, not what a cluster runs.** It doesn't
contact a cluster or run Helm or Kustomize.

<!-- generated: facts -->

- ID: `kubernetes-resources`
- Extraction schema:
  [`architecture/v0`](../../reference/schemas/architecture.md)
- Drawn by default with: [`infrastructure`](../renderers/graph.md)
- Needs `--trust`: No (`none`)
- Default timeout: 30 seconds (`execution.timeoutMs` 30000)
- Suggested when the repository has: `**/*.yaml`, `**/*.yml`

<!-- end generated: facts -->

## When to use it

Use this extractor in a repository that keeps Kubernetes manifests, or that
commits the output of `helm template` or `kustomize build`. It answers questions
a YAML diff makes hard to see: whether a Service still selects its pods after a
label changed, which workloads read an edited ConfigMap, or whether a Role
gained access to Secrets.

For Tetragon policies, use [`tetragon-policies`](tetragon-policies.md). To
compare a rendered chart's text line by line, use
[`command-output`](command-output.md).

## What it reads

- **Manifests.** Every `.yaml` and `.yml` file, or those `paths` selects. Files
  without Kubernetes objects are skipped, as are Helm charts' templates.
- **Rendered manifests.** With `renderedManifestsPath`, the one committed file
  it names, and nothing else.
- **Fields.** Each object's fields by path, such as
  `spec.template.spec.containers[api].image`. Custom resources are read too, but
  no references are inferred from them.
- **References.** From an Ingress to its Services and TLS Secrets; a Service to
  the workloads whose pods it selects; a workload to its ConfigMaps, Secrets,
  volume claims and ServiceAccount; a HorizontalPodAutoscaler to its target; and
  a role binding to its role and ServiceAccounts.

A Secret's keys are shown, never its values. Literals under secret-sounding
names in other objects, passwords in URLs and secret-sounding flags read
`(sensitive value)`.

## Options

<!-- generated: inputs -->
<!-- prettier-ignore -->
| Input | Meaning |
|---|---|
| `exclude` | Array of globs to skip. |
| `namespace` | Namespace of the objects that name none; custom resources are left without one. |
| `paths` | Array of globs selecting the manifests to read; default every .yaml and .yml file. Files without Kubernetes objects, and Helm charts' templates, are skipped. |
| `renderedManifestsPath` | A committed file of rendered manifests (helm template or kustomize build output) to read instead of paths. |

<!-- end generated: inputs -->

### Helm and Kustomize

Render each environment to a file, commit it, and name it:

```sh
helm template shop charts/shop -f charts/shop/values-prod.yaml > rendered/prod.yaml
```

```json
"inputs": {"renderedManifestsPath": "rendered/prod.yaml", "namespace": "shop"}
```

The file has to be committed: a file that a CI step writes and leaves untracked
isn't part of the revision, so the GitHub Action doesn't read it.

### Several environments

One object declared in several files, as for staging and production, is read
once: the first by path is kept, and the others are listed as skipped. Use one
projection for each environment, with its own `paths` or
`renderedManifestsPath`.

## What a comparison shows

Objects are added, removed or modified, and a modified one lists the fields that
changed with their old and new values. A reference that appears or disappears is
drawn as an added or removed arrow, so a Service that stops selecting its
Deployment loses its arrow even though the Service itself didn't change. Changes
keep their plain words (Added, Removed, Modified), because nothing here is
planned. Select a resource to bring forward everything that refers to it.

## Start from this definition

<!-- generated: definition -->

```json
{
  "extractor": "kubernetes-resources",
  "id": "kubernetes-resources",
  "renderer": "infrastructure",
  "title": "Kubernetes resources"
}
```

<!-- end generated: definition -->

## Limitations

- Helm templates and Kustomize overlays aren't rendered. A Kustomize patch that
  `paths` selects reads as an object of its own, or as a repeat of the one it
  patches, so read the rendered output instead.
- A change to a Secret's value alone doesn't show.
- A text of several lines, or over 240 characters, reads as its size and digest,
  so a comparison shows that it changed but not where.
- A secret under a name that doesn't sound like one is shown as written, if it's
  on one line.
- Generated values, such as random passwords and certificates in a chart, change
  on every render and show as changes.
- References to objects the manifests don't declare are counted, not drawn.
- Reordering a list whose items have names shows only where the order matters:
  init containers, environment variables that refer to one another, and custom
  resources' lists.
- Objects with the same `generateName` prefix are told apart by position, so
  adding one before another shows as a change to both.

## Related

- [`graph`](../renderers/graph.md) — draws this graph using its `infrastructure`
  presentation.
- [`terraform-infrastructure`](terraform-infrastructure.md) — the infrastructure
  a Terraform plan changes.
- [The infrastructure model](../../models/infrastructure-model.md) — the shared
  model, and how Kubernetes objects map onto it.

## How it works

See the
[package README](../../../packages/extractors/kubernetes-resources/README.md)
for details on IDs, values and redaction.

## Build your own

Check the built-in options first: `paths`, `exclude`, `renderedManifestsPath`
and `namespace` select manifests however your repository stores them. To add
your own conventions, such as an owner annotation or the Secret a custom
resource creates, compose a pass on top of this built-in
([Extending](../../../packages/extractors/kubernetes/README.md#extending)).
Consider writing a custom extractor for something manifests don't hold, such as
a live cluster's state.

**With the CLI**, keep this extractor's renderer:

```sh
projections init <id> --language node --renderer infrastructure
```

[Write your first extractor](../../guides/first-extractor.md) walks through a
complete example.
