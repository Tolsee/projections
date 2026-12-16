---
section: authoring
---

- **Teach `azure-what-if` the references your tags imply and the names your secrets have** (#1200). `azure-what-if` was decomposed and is now composable: it is built from its public library, the `projections-extractor-arm` crate, whose named passes (`what-if`, `resources`, `containment`, `references`, `dependencies`) read a what-if result, list its resources, contain them, join them by the resource IDs in their properties and add the template's `dependsOn`. A reference your convention implies, such as a tag naming the Key Vault a resource reads, is one a pass adds after `references`; a word your secrets' names have is one a pass teaches the secret rule before `resources`. The extractor keeps every resource, containment and reference the built-in draws; see [Extending](packages/extractors/azure-what-if/README.md#extending). The built-in's extractions are unchanged.
