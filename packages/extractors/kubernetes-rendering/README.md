---
description: "Renders Kubernetes manifests with the user's own Helm or Kustomize, for the extractors that read them"
---

# Kubernetes rendering

`projections-extractor-kubernetes-rendering` is a public library shared by
[`kubernetes-resources`](../kubernetes-resources/README.md) and
[`tetragon-policies`](../tetragon-policies/README.md); it registers no extractor
itself. It renders manifests with the user's own tool:

- `helm_template` runs `helm template` on the chart `inputs.helm` names, with
  the values files the revision has.
- `kustomize_build` runs `kustomize build` on the directory `inputs.kustomize`
  names.

Both run without a shell, in the examined revision, and only with trust, because
Helm post-renderers and Kustomize plugins run code. Neither installs anything or
downloads a chart's dependencies. Each returns nothing for a revision without
the chart or kustomization.

`Rendered::again` runs the same command once more, so an extractor can tell what
a chart makes up on each render, such as a random password, from what the
revision says.

`helm_program`, `kustomize_program` and `relevance` describe what the inputs run
and which files change the result.

## Tests

The extractors that use it test it, with a stand-in tool:

```sh
cargo test -p projections-extractor-tetragon-policies -p projections-extractor-kubernetes-resources
```
