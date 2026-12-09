## 7. Preflight (first)
- [x] 7.1 Fix E0433 in graph_lock.rs and graph_query.rs using cfg-specific symlink tests plus portable tests on all platforms. Run existing CI matrix; resolve any newly exposed platform failures without removing Windows. Record failing baseline and fix.
## 7. Serializer (parallel with path characterization)
- [x] 7.2 Add hand-authored legacy .kg/JSON/redb fixtures and a field-by-field semantic assertion helper. Prove generated source_files, importance, confidence, provenance, dates and domain_area are lost on current .kg save. Include edge and note metadata and legacy compressed text.
- [x] 7.3 Fix serialize_kg/parser round-trip; assert migration, unrelated node edit, generated record edit and export/reload preserve all supported values. Retired fields stay absent; scanner does not return. Run graph_mutation and graph_query tests.
## 7. Identity and safe migration
- [x] 7.4 Add alias mutation test: target and symlink, write through alias, verify alias remains symlink and target has edit; add two-process writer and distinct basename cases. Normalize actual path once through lock/load/save/sidecars; test relative cwd and dangling alias rejection. Audit lock lifetimes.
- [x] 7.5 Move legacy upgrade out of read path. Test JSON/.kg/redb find/get/review unchanged bytes, no new primary file; valid explicit mutation migrates only as specified, invalid schema/parse/backup leaves original untouched. Use source+target locks and deterministic race test for two migrations. Preserve explicit legacy mode. Replace old implicit migration expectations.
- [x] 7.6 Fail closed for unreadable schema, malformed format, invalid import/merge and write to an existing graph via export/split. Test permission error using a deterministic seam rather than root-dependent chmod. Assert no graph mutation or new target before validation.
## 7. Snapshot and commit boundary
- [x] 7.7 Introduce exact-snapshot fingerprint through GraphStore and find/get paths. Add barrier-controlled test loading snapshot A, committing B with same node count but changed text, then attempting index load for A; assert result equals uncached A. Cover missing/corrupt caches, same basename isolation, JSON/.kg/redb. Run retrieval_quality and persistence_hardening.
- [x] 7.8 Implement typed storage commit outcome; test PreCommit, Backup, DirSync, IndexWrite, PostCommit and EventLog seams against primary bytes plus structured CRUD result. No false rollback or lost warning. Document platform durability limits.
## 7. Index build identity (7E; after 7C)
- [x] 7.9 Implement immutable normalization/build fingerprints, length-prefix canonical inputs, unit-test equivalent/reordered maps and changed settings/version. Preserve default normalizer.
- [x] 7.10 Persist coherent source/indexed/build identity and verify all load/reuse/refresh and supplied-index paths; test metadata refresh, old/corrupt formats, mismatching build and no primary change.
- [x] 7.11 Add actual two-process redb regression for differing KG_SCORE_SYNONYMS and cached/uncached parity; prove metadata-only fast-path reuse with deterministic evidence. Run index, retrieval_quality and persistence_hardening.
## 7. Gate
- [x] 7.12 Run all focused tests plus common gate in openspec/README.md; test migration/alias on actual supported platforms, record exact CI jobs and unresolved specialized platform limitations. Update migration/troubleshooting and Unreleased. Validate and archive only after green required checks.
