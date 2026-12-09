#!/usr/bin/env python3
"""Generate the debugging corpus (graph.json + golden.json).
Invented content for InvoiceFlow, a synthetic billing platform runbook graph.
Run: python3 gen.py
"""
import json, os
HERE = os.path.dirname(os.path.abspath(__file__))
T = "2026-01-01T00:00:00Z"

def node(id_, type_, name, desc, facts, alias, imp=0.5, created=T, vf="", vt=""):
    return {"id": id_, "type": type_, "name": name,
            "properties": {"description": desc, "domain_area": "operations",
                           "provenance": "U", "confidence": 0.9, "created_at": created,
                           "importance": imp, "key_facts": facts, "alias": alias,
                           "valid_from": vf, "valid_to": vt},
            "source_files": ["docs/runbook.md"]}

def edge(s, r, t): return {"source_id": s, "relation": r, "target_id": t}
def note(id_, node_id, body, tags):
    return {"id": id_, "node_id": node_id, "body": body, "tags": tags,
            "author": "fixture", "created_at": T, "provenance": "U",
            "source_files": ["docs/runbook.md"]}

nodes = [
 node("service:invoice_generator","Interface","Invoice Generator","Issues numbered invoices for tenants",["Invoice numbers unique per tenant series","Numbering allocated from a database sequence"],["Faktury"],0.8),
 node("service:pdf_renderer","Interface","PDF Renderer","Renders invoice documents to PDF",["Headless browser renders HTML invoices","Font bundle pinned per release"],["Renderer PDF"],0.7),
 node("service:email_dispatcher","Interface","Email Dispatcher","Sends invoice emails to customers",["Provider bounce webhooks tracked hourly","Retry queue with exponential backoff"],["Wysylka maili"],0.7),
 node("service:payment_reconciler","Interface","Payment Reconciler","Matches bank statements to open invoices",["Nightly statement import from the bank","Unmatched lines parked for manual review"],["Reconciler"],0.6),
 node("service:tax_calculator","Interface","Tax Calculator","Computes VAT rates per jurisdiction",["Rate table versioned by effective date","Reverse charge rules for EU B2B"],["Kalkulator podatkow"],0.7),
 node("service:tenant_provisioner","Interface","Tenant Provisioner","Creates tenant workspaces and default series",["Provisioning is asynchronous via queue","Seed data loaded from templates"],["Provisioning"],0.5),
 node("service:report_exporter","Interface","Report Exporter","Builds CSV and XLSX exports for accountants",["Exports capped at 100000 rows","Large exports generated in background jobs"],["Eksport raportow"],0.5),
 node("service:webhook_relayer","Interface","Webhook Relayer","Forwards tenant webhooks to customer endpoints",["Per tenant signing secret rotation","Delivery attempts logged with payload hash"],["Przekaznik webhookow"],0.5),
 node("service:fx_rate_fetcher","Interface","FX Rate Fetcher","Downloads daily exchange rates for foreign invoices",["Rates frozen at invoice issue date","Source central bank feed"],["Kursy walut"],0.6),
 node("service:audit_logger","Interface","Audit Logger","Writes immutable audit trail of invoice events",["Append only storage with hash chain","Legal retention seven years"],["Dziennik audytu"],0.6),
 node("service:session_service","Interface","Session Service","Tracks operator sessions in the back office",["Session token rotation on privilege change","Idle timeout thirty minutes"],["Sesje"],0.4),
 node("service:file_scanner","Interface","File Scanner","Scans uploaded attachments for malware",["Quarantine bucket for positives","Scan verdict cached by content hash"],["Skaner plikow"],0.4),
 node("service:thumbnail_worker","Interface","Thumbnail Worker","Generates previews for attached documents",["Preview queue separate from invoice queue","Failed previews retried three times"],["Miniatury"],0.3),
 node("datastore:log_aggregator","DataStore","Log Aggregator","Central structured log storage",["Retention thirty days hot tier","Indexed by trace id and tenant"],["Centralny log"],0.7),
 node("datastore:metrics_store","DataStore","Metrics Store","Time series metrics for alerting",["Scrape interval fifteen seconds","Aggregation windows five minutes"],["Magazyn metryk"],0.6),
 node("datastore:dead_letter_queue","DataStore","Dead Letter Queue","Parking lot for messages that failed processing",["Messages kept fourteen days","Replay tooling preserves original headers"],["Kolejka DLQ"],0.7),
 node("datastore:invoice_archive","DataStore","Invoice Archive","Cold storage for issued invoice PDFs",["Object lock legal hold enabled","Retrieval within four hours"],["Archiwum faktur"],0.5),
 node("datastore:cache_cluster","DataStore","Cache Cluster","Redis cluster for hot keys",["Eviction volatile lfu","Replication across two zones"],["Klaster cache"],0.5),
 node("datastore:search_cluster","DataStore","Search Cluster","Full text search over invoice references",["Index refresh every five minutes","Synonym expansion for Polish terms"],["Klaster wyszukiwania"],0.4),
 node("concept:duplicate_invoices","Concept","Duplicate Invoices","Same invoice number issued twice",["Sequence gaps checked nightly","Duplicate alerts routed to oncall"],["Duplikaty faktur"],0.9),
 node("concept:pdf_corruption","Concept","PDF Corruption","Generated PDFs with broken content streams",["Symptoms blank pages and garbled glyphs","Renderer OOM under large attachments"],["Uszkodzone PDFy"],0.8),
 node("concept:missing_tax_id","Concept","Missing Tax ID","Invoices issued without buyer tax identifier",["Validation moved to checkout form","Legacy tenants backfilled quarterly"],["Brak NIP"],0.6),
 node("concept:stale_exchange_rates","Concept","Stale Exchange Rates","FX table older than the allowed window",["Fetcher alarm at twenty six hours","Invoices fall back to previous day rates"],["Nieaktualne kursy"],0.7),
 node("concept:email_bounce_spike","Concept","Email Bounce Spike","Sudden rise in hard bounces",["Mostly stale customer addresses","Suppression list updated hourly"],["Skok odrzutow"],0.7),
 node("concept:queue_backlog","Concept","Queue Backlog","Processing queue depth above safe threshold",["Backlog alarm at ten thousand messages","Consumers scale on depth"],["Zator kolejki"],0.8),
 node("concept:clock_skew","Concept","Clock Skew","Hosts disagree on current time",["NTP disciplined on every node","Skew above two seconds blocks deploys"],["Rozjazd zegarow"],0.6),
 node("concept:error_econnreset","Concept","ECONNRESET errors","Upstream resets idle keepalive connections",["Seen behind the load balancer at idle timeout","Mitigated by shorter keepalive reuse"],["Bledy resetowania polaczenia"],0.8),
 node("concept:error_etimeout","Concept","ETIMEDOUT errors","Connections timing out to the database",["Pool exhaustion under peak reports","Statement timeout sixty seconds"],["Przekroczenie czasu polaczenia"],0.8),
 node("concept:error_econnrefused","Concept","ECONNREFUSED errors","Connection refused by a restarting upstream",["Deploy restarts cause short refusal bursts","Client retries with jitter"],["Odmowa polaczenia"],0.7),
 node("concept:load_balancer","Concept","Load Balancer","Distributes traffic across app instances",["Health checks every ten seconds","Connection draining on deploy"],["Balanser"],0.5),
 node("concept:tls_certificate","Concept","TLS Certificate","Serving certificates for tenant domains",["Expiry alert at thirty days","Auto renewal via ACME"],["Certyfikat TLS"],0.7),
 node("concept:dns_record","Concept","DNS Record","Public DNS for tenant custom domains",["CNAME to tenant endpoint","TTL five minutes during migrations"],["Rekord DNS"],0.5),
 node("concept:feature_flag","Concept","Feature Flag","Runtime switches for gradual rollouts",["Kill switch evaluated per request","Flags expire after ninety days"],["Flaga funkcji"],0.5),
 node("concept:oncall_rotation","Concept","On-call Rotation","Weekly duty roster for incident response",["Primary and secondary responders","Handover note required"],["Dyzury"],0.6),
 node("concept:rate_limiting","Concept","Rate Limiting","Per tenant request throttling",["Token bucket per tenant","429 responses carry retry hint"],["Limitowanie zapytan"],0.5),
 node("concept:circuit_breaker","Concept","Circuit Breaker","Stops calls to a failing dependency",["Opens at fifty percent failure rate","Half open probe after thirty seconds"],["Wylacznik obwodowy"],0.6),
 node("concept:health_check","Concept","Health Check","Liveness and readiness probes",["Readiness fails when queue saturated","Liveness restarts wedged workers"],["Sondy zdrowia"],0.5),
 node("concept:tenant_quota","Concept","Tenant Quota","Per tenant resource ceilings",["Invoice quota resets monthly","Quota breach degrades exports first"],["Limity najemcy"],0.5),
 node("concept:office_kitchen","Concept","Office Kitchen","Kitchen supplies and coffee machine service",["Coffee machine serviced monthly"],["Kuchnia biurowa"],0.1),
 node("concept:team_offsite","Concept","Team Offsite","Annual team workshop logistics",["Venue booked six months ahead"],["Wyjazd zespolu"],0.1),
 node("process:invoice_duplicate_runbook","Process","Duplicate Invoice Runbook","Steps to void and reissue duplicated invoices",["Void original in the ledger first","Notify affected tenants within one hour"],["Runbook duplikatow"],0.9),
 node("process:dlq_replay","Process","Dead Letter Replay","Reprocessing parked messages after a fix",["Replay in batches of one hundred","Poison messages quarantined again"],["Odtwarzanie z DLQ"],0.8),
 node("process:certificate_rotation","Process","Certificate Rotation","Replacing expiring TLS certificates",["Renew thirty days before expiry","Verify chain on staging first"],["Rotacja certyfikatow"],0.7),
 node("process:db_failover","Process","Database Failover","Promoting the standby database",["Failover drill quarterly","Writes paused during promotion"],["Przelaczenie bazy"],0.8),
 node("process:rollback_release","Process","Release Rollback","Reverting a bad deployment",["Previous build kept warm","Feature flags disabled before rollback"],["Wycofanie wydania"],0.8),
 node("process:nightly_reconciliation","Process","Nightly Reconciliation","Overnight matching of payments and invoices",["Breaks reported to finance channel","Runs outside peak window"],["Nocne uzgodnienie"],0.6),
 node("process:backup_restore_drill","Process","Backup Restore Drill","Periodic restore verification",["Restore to isolated environment","Checksum comparison of invoice counts"],["Test przywracania"],0.6),
 node("bug:pdf_font_missing","Bug","Missing PDF Font Glyphs","Some glyphs render as empty boxes",["Known after renderer upgrade in March","Workaround bundle fallback fonts"],["Brak czcionek"],0.8),
 node("bug:tz_dst_invoice","Bug","DST Invoice Date Shift","Invoice dates shift by one hour at DST change",["Server timezone pinned to UTC in config","Display layer converts to tenant zone"],["Zmiana czasu"],0.7),
 node("bug:retry_storm","Bug","Retry Storm","Synchronised retries amplify an outage",["Clients retry without jitter","Backoff added in dispatcher v2"],["Burzliwe ponowienia"],0.8),
 node("rule:escalation_policy","Rule","Escalation Policy","Who gets paged at each severity",["Sev1 page immediate","Sev2 ticket within business hours"],["Zasady eskalacji"],0.7),
 node("rule:dlq_retention","Rule","DLQ Retention","How long dead letters are kept",["Fourteen days then purge","Purge requires oncall approval"],["Retencja DLQ"],0.6),
 node("rule:change_freeze","Rule","Change Freeze","Deployment restrictions in peak windows",["Freeze during year end close","Emergency fixes need CTO approval"],["Okres zamrozenia"],0.6),
 node("decision:structured_logging","Decision","Structured Logging Decision","JSON logs with trace ids everywhere",["Logs shipped to the aggregator","Human readable text logs retired"],["Logi strukturalne"],0.7,"2022-04-01T00:00:00Z",""),
 node("decision:plaintext_logs","Decision","Plain Text Logs Decision","Former free format log lines",["Superseded by structured logging","Parsing rules were brittle"],["Logi tekstowe"],0.3,"2020-01-01T00:00:00Z","2022-03-31T00:00:00Z"),
 node("feature:status_page","Feature","Public Status Page","Customer facing service status",["Updated manually during incidents"],["Strona statusu"],0.3),
]

edges = [
 edge("service:invoice_generator","USES","service:tax_calculator"),
 edge("service:invoice_generator","USES","service:pdf_renderer"),
 edge("service:invoice_generator","QUEUES_IN","datastore:dead_letter_queue"),
 edge("service:pdf_renderer","STORED_IN","datastore:invoice_archive"),
 edge("service:email_dispatcher","USES","concept:email_bounce_spike"),
 edge("service:payment_reconciler","REPORTS_TO","process:nightly_reconciliation"),
 edge("service:fx_rate_fetcher","FEEDS","service:invoice_generator"),
 edge("service:audit_logger","STORED_IN","datastore:log_aggregator"),
 edge("service:report_exporter","EXHAUSTS","concept:error_etimeout"),
 edge("service:webhook_relayer","QUEUES_IN","datastore:dead_letter_queue"),
 edge("concept:duplicate_invoices","RESOLVED_BY","process:invoice_duplicate_runbook"),
 edge("concept:pdf_corruption","CAUSED_BY","bug:pdf_font_missing"),
 edge("concept:stale_exchange_rates","CAUSED_BY","service:fx_rate_fetcher"),
 edge("concept:queue_backlog","MEASURED_IN","datastore:metrics_store"),
 edge("concept:email_bounce_spike","TRACKED_BY","service:email_dispatcher"),
 edge("process:dlq_replay","USES","datastore:dead_letter_queue"),
 edge("process:dlq_replay","FOLLOWS","rule:dlq_retention"),
 edge("process:certificate_rotation","RENEWS","concept:tls_certificate"),
 edge("process:db_failover","PROMOTES","datastore:cache_cluster"),
 edge("process:rollback_release","DISABLES","concept:feature_flag"),
 edge("bug:retry_storm","AFFECTS","service:email_dispatcher"),
 edge("bug:tz_dst_invoice","AFFECTS","service:invoice_generator"),
 edge("concept:error_econnreset","SEEN_BEHIND","concept:load_balancer"),
 edge("concept:error_etimeout","CAUSED_BY","concept:queue_backlog"),
 edge("concept:circuit_breaker","PROTECTS","service:payment_reconciler"),
 edge("concept:health_check","GATES","process:rollback_release"),
 edge("process:invoice_duplicate_runbook","FOLLOWS","rule:escalation_policy"),
 edge("decision:structured_logging","REPLACES","decision:plaintext_logs"),
 edge("service:tenant_provisioner","USES","datastore:cache_cluster"),
 edge("service:session_service","STORED_IN","datastore:cache_cluster"),
 edge("service:file_scanner","QUARANTINES_IN","datastore:dead_letter_queue"),
 edge("service:thumbnail_worker","CONSUMES","datastore:dead_letter_queue"),
 edge("concept:rate_limiting","APPLIES_TO","service:report_exporter"),
 edge("concept:oncall_rotation","STAFFS","process:db_failover"),
 edge("rule:change_freeze","RESTRICTS","process:rollback_release"),
 edge("datastore:log_aggregator","INDEXED_IN","datastore:search_cluster"),
 edge("concept:tenant_quota","LIMITS","service:invoice_generator"),
 edge("service:email_dispatcher","PROTECTED_BY","concept:circuit_breaker"),
]

notes = [
 note("note:econnreset_lb","concept:error_econnreset","ECONNRESET traces correlate with load balancer idle timeout of sixty seconds versus keepalive seventy five",["keepalive","load balancer"]),
 note("note:dlq_poison_pill","datastore:dead_letter_queue","One poison message with corrupted tenant id loops forever; quarantine tag added to replay tool",["poison","replay"]),
 note("note:pdf_oom_large","service:pdf_renderer","Renderer OOM happens on invoices with more than forty attachments; attachment cap proposed",["oom","attachments"]),
 note("note:dst_two_tenants","bug:tz_dst_invoice","Only tenants in two timezones saw the one hour shift; others pinned to UTC already",["dst","timezone"]),
 note("note:failover_write_pause","process:db_failover","Promotion pauses writes for ninety seconds; status page macro prepared",["failover","writes"]),
 note("note:bounce_suppression","concept:email_bounce_spike","Hard bounce suppression list synced hourly; stale addresses dominate the spike",["bounce","suppression"]),
 note("note:quota_export_first","concept:tenant_quota","Quota breach degrades report exports before invoicing by design",["quota","exports"]),
 note("note:cert_chain_staging","process:certificate_rotation","Staging chain verification caught an intermediate expiry last rotation",["certificate","staging"]),
 note("note:retry_jitter_fix","bug:retry_storm","Dispatcher v2 adds full jitter; storm pattern not seen since rollout",["retry","jitter"]),
 note("note:sequence_gap_check","concept:duplicate_invoices","Nightly sequence gap check found a voided invoice mistaken for a duplicate",["sequence","void"]),
 note("note:clock_skew_deploy","concept:clock_skew","Deploys blocked twice by skew above two seconds on freshly provisioned hosts",["clock","deploy"]),
 note("note:log_trace_coverage","datastore:log_aggregator","Trace id coverage reached ninety eight percent after structured logging rollout",["logging","trace"]),
]
graph = {"metadata": {"name": "project-memory-debugging", "schema_version": 1, "version": "1.0",
                      "description": "Synthetic debugging runbook corpus for retrieval evaluation (fixture_version=project-memory/debugging/v1).",
                      "node_count": len(nodes), "edge_count": len(edges)},
         "nodes": nodes, "edges": edges, "notes": notes}

cases = [
 ("exact_id_dlq","exact","datastore:dead_letter_queue",["datastore:dead_letter_queue"],"Exact stored ID of the dead letter queue."),
 ("exact_id_runbook","exact","process:invoice_duplicate_runbook",["process:invoice_duplicate_runbook"],"Exact stored ID of the duplicate runbook."),
 ("exact_name_reconciler","exact","Payment Reconciler",["service:payment_reconciler"],"Unambiguous exact service name."),
 ("alias_duplikaty","alias","Duplikaty faktur",["concept:duplicate_invoices"],"Polish alias for duplicate invoices."),
 ("alias_kolejka","alias","Zator kolejki",["concept:queue_backlog"],"Polish alias for queue backlog."),
 ("alias_czcionki","alias","Brak czcionek",["bug:pdf_font_missing"],"Polish alias for the missing fonts bug."),
 ("typo_dlq","typo","dead leter replay batch",["process:dlq_replay"],"Misspelled dead letter in a replay query."),
 ("typo_reconciler","typo","paymnt reconciler nightly",["service:payment_reconciler"],"Misspelled payment reconciler."),
 ("symptom_duplicate","symptom","same invoice number issued twice",["concept:duplicate_invoices"],"Symptom text from the duplicate invoices fact."),
 ("symptom_pdf","symptom","blank pages garbled glyphs broken pdf",["concept:pdf_corruption"],"Symptom description of PDF corruption."),
 ("symptom_bounce","symptom","sudden rise hard bounces stale addresses",["concept:email_bounce_spike"],"Bounce spike symptom terms."),
 ("fact_econnreset","fact","upstream resets idle keepalive connections",["concept:error_econnreset"],"Fact text of the ECONNRESET node."),
 ("fact_etimeout","fact","pool exhaustion peak reports sixty seconds",["concept:error_etimeout"],"Fact text of the ETIMEDOUT node."),
 ("fact_sequences","fact","invoice numbers unique tenant sequence database",["service:invoice_generator"],"Numbering facts of the invoice generator."),
 ("note_keepalive","note","load balancer idle timeout sixty seconds keepalive seventy five",["concept:error_econnreset"],"Terms occur only in the keepalive note."),
 ("note_poison","note","poison message corrupted tenant loops forever quarantine",["datastore:dead_letter_queue"],"Terms occur only in the DLQ poison note."),
 ("rel_pdf_fonts","relationship","pdf glyphs empty boxes font bundle renderer",["bug:pdf_font_missing"],"Bug symptom plus renderer neighbor fact."),
 ("rel_replay_dlq","relationship","replay parked messages dead letter batch hundred",["process:dlq_replay"],"Runbook fact plus DLQ neighbor context."),
 ("rel_fx_stale","relationship","exchange rates older window fetcher alarm",["concept:stale_exchange_rates"],"Symptom plus fetcher neighbor."),
 ("multi_conn_errors","multi","connection errors upstream refused timeout reset",["concept:error_econnreset","concept:error_etimeout","concept:error_econnrefused"],"All three connection error nodes relevant."),
 ("multi_pdf_cluster","multi","pdf renderer fonts corruption glyphs",["service:pdf_renderer","concept:pdf_corruption","bug:pdf_font_missing"],"Renderer, symptom and bug cluster."),
 ("multi_email_cluster","multi","email dispatcher bounce retry",["service:email_dispatcher","concept:email_bounce_spike","bug:retry_storm"],"Dispatcher, bounce symptom and retry bug."),
]

golden = {"fixture_version": "project-memory/debugging/v1", "graph": "project-memory-debugging", "k": 5,
          "cases": [{"id": i, "kind": k, "query": q, "expected": e, "rationale": r} for i,k,q,e,r in cases],
          "no_match": [
            {"id":"neg_crypto","query":"kryptowaluta blockchain"},
            {"id":"neg_nonsense","query":"zzzqqq xyzzy"},
            {"id":"neg_cytology","query":"zygote plasmolyse"},
            {"id":"neg_botany","query":"xylem phloem cambium"},
            {"id":"neg_sajgon","query":"sajgon wezyr"}]}

with open(os.path.join(HERE,"graph.json"),"w") as f: json.dump(graph,f,indent=2,ensure_ascii=False); f.write("\n")
with open(os.path.join(HERE,"golden.json"),"w") as f: json.dump(golden,f,indent=2,ensure_ascii=False); f.write("\n")
aliases = sum(len(n["properties"]["alias"]) for n in nodes)
print(f"nodes={len(nodes)} edges={len(edges)} notes={len(notes)} aliases={aliases} cases={len(cases)}")
