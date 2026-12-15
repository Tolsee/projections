---
section: built-ins
---

- **`kubernetes-resources` shows what a change does to your Kubernetes resources** (#1149). It reads plain manifests, or one committed file of `helm template` or `kustomize build` output (`renderedManifestsPath`), and draws each object in its namespace with the references between Ingresses, Services, workloads, configuration, autoscalers and role bindings. A Service that stops selecting its pods loses its arrow. It runs nothing and needs no `--trust`, and never shows a Secret's values. `projections explore` proposes it where a repository has manifests. Add your own conventions with the public `projections-extractor-kubernetes` crate.
