---
section: authoring
---

- **Teach `tetragon-policies` your annotations and your platform's workload resources** (#1201). `tetragon-policies` was decomposed and is now composable: it is built from its public library, the `projections-extractor-tetragon` crate, whose named passes (`sources`, `crds`, `policies`, `agent`, `kernels`, `workloads`) find and read the policies and add the deployment facts. What your annotations say about a policy, such as the team that owns it, is a pass after `policies` that reads each policy's resource as declared; a workload resource of your platform's own, which `workloadPaths` skips, is a kind a pass teaches the built-in before `workloads`, with where its pod template is. The extractor keeps every policy, hook and workload the built-in draws; see [Extending](packages/extractors/tetragon-policies/README.md#extending). The built-in's extractions are unchanged.
