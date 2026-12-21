# Kubernetes resources

This extractor reads the Kubernetes objects your manifests declare and draws
them by namespace, joined by what refers to what: Ingresses to Services,
Services to the workloads they select, workloads to their configuration,
autoscalers to what they scale, and role bindings to their roles. Compared
across a pull request, it shows which resources change, which fields changed on
each, and which connections appear or break.

**It shows what the manifests declare, not what a cluster runs.** It doesn't
contact a cluster. It runs your own Helm only when you name a chart to render,
and only with `--trust`.

<!-- generated: facts -->

- ID: `kubernetes-resources`
- Extraction schema:
  [`architecture/v0`](../../reference/schemas/architecture.md)
- Drawn by default with: [`infrastructure`](../renderers/graph.md)
- Needs `--trust`: When it runs ecosystem tools or repository code
  (`when-executing-tools`)
- Default timeout: 3 minutes (`execution.timeoutMs` 180000)
- Suggested when the repository has: `**/*.yaml`, `**/*.yml`

<!-- end generated: facts -->

## When to use it

Use this extractor in a repository that keeps Kubernetes manifests, a Helm
chart, or the output of `kustomize build`. It answers questions a YAML diff
makes hard to see: what one line of a chart's values changes, whether a Service
still selects its pods after a label changed, which workloads read an edited
ConfigMap, or whether a Role gained access to Secrets.

For Tetragon policies, use [`tetragon-policies`](tetragon-policies.md). To
compare a rendered chart's text line by line, use
[`command-output`](command-output.md).

## What it reads

- **Manifests.** Every `.yaml` and `.yml` file, or those `paths` selects. Files
  without Kubernetes objects are skipped, as are Helm charts' templates.
- **A Helm chart.** With `helm`, what `helm template` renders from the chart it
  names. Other manifests are read only when `paths` selects them.
- **Rendered manifests.** With `renderedManifestsPath`, the one file it names,
  and nothing else.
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
| `helm` | {chart, values?, releaseName?, namespace?, helmPath?}: render a chart in the repository with helm template (requires trust), and read paths only when it is set too. |
| `namespace` | Namespace of the objects that name none, by default helm.namespace; custom resources are left without one. |
| `paths` | Array of globs selecting the manifests to read; default every .yaml and .yml file. Files without Kubernetes objects, and Helm charts' templates, are skipped. |
| `renderedManifestsPath` | A file of rendered manifests (helm template or kustomize build output) to read instead of paths: a committed one, or one CI writes that execution.buildOutputs declares. |

<!-- end generated: inputs -->

### Helm

Name a chart in the repository, with the values files of one environment:

```json
"inputs": {
  "helm": {
    "chart": "charts/shop",
    "values": ["charts/shop/values-prod.yaml"],
    "releaseName": "shop",
    "namespace": "shop"
  }
}
```

It runs your installed `helm template`, without a shell, so it needs `--trust`:
a chart's post-renderers run code. `helmPath` names another `helm`. Only `chart`
is required. A values file that a revision doesn't have is left out there.

Nothing is downloaded. A chart with dependencies needs them in its `charts/`
directory, committed or put there by an earlier step (`helm dependency build`);
without them, Helm fails, naming the missing ones.

Helm reads only the chart and the values files you name, each as a path in the
repository: a name can't be an option or a URL, a values file's name can't hold
a comma, and `releaseName` and `namespace` must be names Kubernetes accepts.
Helm's own cache, settings and plugins on the machine aren't used: each run gets
empty ones.

The chart is rendered twice, to tell what it makes up from what it says. A value
that differs, such as a random password's checksum, reads
`(differs on every render)`, so it isn't a change on every pull request.

### Kustomize, or Helm without `--trust`

Render to a file in an earlier step of the job, and name it:

```sh
kustomize build overlays/prod > rendered/prod.yaml
```

```json
"inputs": {"renderedManifestsPath": "rendered/prod.yaml", "namespace": "shop"},
"execution": {"buildOutputs": ["rendered/prod.yaml"]}
```

[`execution.buildOutputs`](../../runner/execution.md#build-outputs) lets it read
a file that isn't committed. Leave it out if you commit the file.

### Several environments

One object declared in several files, as for staging and production, is read
once: the first by path is kept, and the others are listed as skipped. Use one
projection for each environment, with its own `paths`, `helm` values or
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

- Kustomize overlays aren't rendered. A Kustomize patch that `paths` selects
  reads as an object of its own, or as a repeat of the one it patches, so read
  the rendered output instead.
- A change to a Secret's value alone doesn't show.
- A text of several lines, or over 240 characters, reads as its size and digest,
  so a comparison shows that it changed but not where.
- A secret under a name that doesn't sound like one is shown as written, if it's
  on one line.
- A value a chart takes from the clock, such as today's date, can be the same in
  two renders in a row, and then shows as a change later. Values made up in a
  file of rendered manifests always show as changes.
- Helm's `lookup` finds nothing, because no cluster is contacted.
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

Check the built-in options first: `paths`, `exclude`, `helm`,
`renderedManifestsPath` and `namespace` select manifests however your repository
stores them. To add your own conventions, such as an owner annotation or the
Secret a custom resource creates, compose a pass on top of this built-in
([Extending](../../../packages/extractors/kubernetes/README.md#extending)).
Consider writing a custom extractor for something manifests don't hold, such as
a live cluster's state.

**With the CLI**, keep this extractor's renderer:

```sh
projections init <id> --language node --renderer infrastructure
```

[Write your first extractor](../../guides/first-extractor.md) walks through a
complete example.
