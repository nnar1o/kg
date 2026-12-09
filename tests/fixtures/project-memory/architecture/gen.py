#!/usr/bin/env python3
"""Generate the architecture corpus (graph.json + golden.json).
Invented content for ParcelForge, a synthetic parcel platform.
Run: python3 gen.py  (writes graph.json and golden.json next to this file)
"""
import json, os
HERE = os.path.dirname(os.path.abspath(__file__))
T = "2026-01-01T00:00:00Z"

def node(id_, type_, name, desc, facts, alias, imp=0.5, created=T, vf="", vt=""):
    return {"id": id_, "type": type_, "name": name,
            "properties": {"description": desc, "domain_area": "logistics",
                           "provenance": "U", "confidence": 0.9, "created_at": created,
                           "importance": imp, "key_facts": facts, "alias": alias,
                           "valid_from": vf, "valid_to": vt},
            "source_files": ["docs/architecture.md"]}

def edge(s, r, t): return {"source_id": s, "relation": r, "target_id": t}

def note(id_, node_id, body, tags):
    return {"id": id_, "node_id": node_id, "body": body, "tags": tags,
            "author": "fixture", "created_at": T, "provenance": "U",
            "source_files": ["docs/architecture.md"]}

nodes = [
 node("interface:api_gateway","Interface","API Gateway","Single entry point routing external traffic to internal services",["Rate limit 1000 requests per minute per client","JWT validation at the edge","Request correlation id propagation"],["Gateway","Brama API"],0.8),
 node("service:order_service","Interface","Order Service","Accepts orders and drives the order lifecycle state machine",["Order states pending paid dispatched delivered","Idempotent order creation by client reference"],["Zamowienia","Orders"],0.8),
 node("service:tracking_service","Interface","Tracking Service","Serves shipment tracking status to customers and support",["Polling cadence every 30 seconds for active shipments","Status projection refreshed from tracking events"],["Sledzenie przesylki","Shipment Tracking"],0.7),
 node("service:tracking_projector","Interface","Tracking Projector","Builds the read model for tracking from the event stream",["Replays events after schema migration","Read model stored in the tracking event store"],["Projector sledzenia"],0.6),
 node("interface:parcel_tracking_api","Interface","Parcel Tracking API","Public tracking endpoint for recipients without an account",["Anonymous access limited to 5 lookups per hour","Returns coarse status only, no courier identity"],["Public Tracking API"],0.6),
 node("service:locker_service","Interface","Locker Service","Manages parcel locker fleet and compartment allocation",["Compartment sizes S M L XL","Door actuator firmware rollout staged by region"],["Paczkomaty","Locker Network"],0.8),
 node("service:payment_service","Interface","Payment Service","Charges recipients and sellers through the payment provider",["Idempotency key required on every charge","Provider PayNord webhook signature verified"],["Platnosci"],0.8),
 node("service:notification_service","Interface","Notification Service","Sends email push and SMS notifications about shipment events",["SMS fallback after two bounced emails","Quiet hours 22 to 6 suppress push"],["Powiadomienia"],0.6),
 node("service:route_optimizer","Interface","Route Optimizer","Sequences courier stops to minimise drive time",["Reoptimises route on every failed delivery","Considers locker drop-off capacity"],["Optymalizator tras"],0.6),
 node("service:address_validator","Interface","Address Validator","Normalises and validates postal addresses",["Rejects PO boxes for locker delivery","Uses national address registry"], ["Walidacja adresow"],0.5),
 node("service:geocoder","Interface","Geocoder","Converts addresses to coordinates for routing",["Cache TTL 24 hours in Redis"],["Geokoder"],0.4),
 node("service:auth_service","Interface","Auth Service","Issues tokens for internal services and partner APIs",["OAuth2 client credentials flow","Token lifetime 15 minutes"],["Uwierzytelnianie"],0.7),
 node("interface:driver_api","Interface","Driver API","Mobile backend for courier handhelds",["Offline scan queue synced over TLS","Battery-aware polling intervals"],["API kuriera"],0.6),
 node("interface:customer_webhook","Interface","Customer Webhook","Delivers signed lifecycle events to seller systems",["Retry with exponential backoff 24 hours","HMAC signature header X-ParcelForge-Signature"],["Webhook klienta"],0.5),
 node("service:pricing_service","Interface","Pricing Service","Computes shipping price from tariff zones and options",["Tariff zone by destination postcode prefix","COD surcharge 1 percent of value"],["Cennik"],0.6),
 node("service:returns_service","Interface","Returns Service","Handles return labels and refund handoff",["Return window 14 days from delivery","Refund released after locker drop scan"],["Zwroty"],0.5),
 node("interface:event_bus","Interface","Event Bus","Publish subscribe backbone carrying domain events between services",["Kafka topics retained 7 days for replay","Schema registry enforces backward compatibility"],["Magistrala zdarzen","Kafka bus"],0.9),
 node("service:label_service","Interface","Label Service","Renders shipping labels in ZPL and PDF",["Label PDF archived 7 years in object storage","Printer handshake over USB serial"],["Etykiety"],0.4),
 node("datastore:orders_db","DataStore","Orders Database","PostgreSQL primary store for orders and shipments",["Partitioned monthly by creation date","Point in time recovery 35 days"],["Baza zamowien"],0.8),
 node("datastore:tracking_event_store","DataStore","Tracking Event Store","Append only journal of tracking events",["Immutable entries, compensating events only","Queryable by shipment public id"],["Dziennik zdarzen sledzenia"],0.7),
 node("datastore:redis_cache","DataStore","Redis Cache","Shared cache for geocoder answers and rate limits",["Eviction policy allkeys lru","Cluster mode across three nodes"],["Cache"],0.5),
 node("datastore:search_index","DataStore","Search Index","Full text index over shipment references for support tooling",["Rebuilt nightly from orders database","Alias weight boosts exact references"],["Indeks wyszukiwania"],0.4),
 node("datastore:object_storage","DataStore","Object Storage","S3 compatible storage for labels and proof photos",["Lifecycle rule moves photos to glacier after 90 days","Versioning enabled on the labels bucket"],["Magazyn plikow"],0.5),
 node("datastore:session_store","DataStore","Session Store","Stores driver app sessions",["Session TTL 12 hours","Bound to device fingerprint"],["Magazyn sesji"],0.3),
 node("concept:shipment","Concept","Shipment","The physical parcel moving through the network",["Maximum weight 30 kg","Every shipment has a public tracking number"],["Przesylka"],0.7),
 node("concept:parcel_locker","Concept","Parcel Locker","Unattended locker terminal for pickup and drop-off",["Solar powered rural units report hourly","Each terminal has S M L XL compartments"],["Paczkomat"],0.7),
 node("concept:delivery_window","Concept","Delivery Window","Promised time interval for courier delivery",["Two hour windows for express products","Missed window triggers notification"],["Okno dostawy"],0.5),
 node("concept:tariff_zone","Concept","Tariff Zone","Pricing region derived from destination postcode",["Four zones domestic one international"],["Strefa taryfowa"],0.5),
 node("concept:sla","Concept","SLA","Service level agreement for on time delivery",["Target 98 percent on time imports","Credits issued automatically below threshold"],["Umowa SLA"],0.6),
 node("concept:tracking_status","Concept","Tracking Status","Customer visible lifecycle state of a shipment",["States created picked sorted out_for_delivery delivered","Internal states collapsed for recipients"],["Status przesylki"],0.6),
 node("concept:proof_of_delivery","Concept","Proof of Delivery","Evidence captured at handover",["Signature plus geotagged photo required","Photo stored in object storage"],["Potwierdzenie odbioru"],0.7),
 node("concept:locker_compartment","Concept","Locker Compartment","Single secure cell inside a parcel locker",["Small cell fits documents only","Occupied cell released after pickup scan"],["Skrytka"],0.5),
 node("concept:courier","Concept","Courier","Person delivering shipments on a route",["Handheld battery lasts one shift","Route assigned by optimizer"],["Kurier"],0.5),
 node("concept:recipient","Concept","Recipient","Person receiving the shipment",["Phone number required for SMS updates","Can redirect to a locker"],["Odbiorca"],0.5),
 node("concept:cod_shipment","Concept","Cash on Delivery Shipment","Shipment paid by the recipient at handover",["Courier collects cash or card","Remittance to seller within 3 business days"],["Pobranie"],0.6),
 node("concept:sortation_hub","Concept","Sortation Hub","Regional warehouse sorting shipments by route",["Night sort window 22 to 4","Conveyor scans every parcel twice"],["Centrum sortowania"],0.6),
 node("concept:shipping_label","Concept","Shipping Label","Printed label carrying routing and tracking data",["ZPL thermal format for warehouse printers","QR code encodes public tracking number"],["Etykieta"],0.4),
 node("concept:office_wifi","Concept","Office Wi-Fi","Office wireless network for staff laptops",["SSID ParcelForge-Staff on every floor","Guest network isolated from production VLAN"], ["Siec biurowa"],0.1),
 node("concept:canteen_menu","Concept","Canteen Menu","Weekly lunch menu in the office canteen",["Soup rotation announced Mondays"],["Menu stolowki"],0.1),
 node("process:delivery_attempt","Process","Delivery Attempt","One courier visit to deliver a shipment",["Scan timestamp recorded on arrival","Photo taken when undelivered"],["Proba doreczenia"],0.6),
 node("process:failed_delivery","Process","Failed Delivery Handling","Workflow after an unsuccessful delivery attempt",["Third failed attempt redirects to locker","Recipient notified by SMS and email"],["Nieudane doreczenie"],0.7),
 node("process:returns_flow","Process","Returns Flow","Seller return shipment lifecycle",["Label emailed to recipient","Refund starts at first carrier scan"],["Proces zwrotu"],0.5),
 node("process:courier_onboarding","Process","Courier Onboarding","Provisioning a new courier account and handheld",["Training video completion required","Handheld enrolled in device management"],["Wdrozenie kuriera"],0.4),
 node("process:peak_season_scaling","Process","Peak Season Scaling","Capacity ramp for November and December peaks",["Black Friday volume forecast 4x baseline","Temporary sortation staff hired"],["Szczyt sezonu"],0.6),
 node("decision:kafka_event_bus","Decision","Event Bus Decision Kafka","Chose Kafka as the event backbone for replayable streams",["Chosen for event replay and retention","Replaced the RabbitMQ broker in 2023"],["Kafka choice"],0.7,"2023-01-15T00:00:00Z",""),
 node("decision:rabbitmq_event_bus","Decision","Event Bus Decision RabbitMQ","Earlier broker choice superseded by Kafka",["Used before 2023","No replay retention beyond queue depth"],["RabbitMQ choice"],0.4,"2021-03-01T00:00:00Z","2022-12-31T00:00:00Z"),
 node("decision:postgres_primary_db","Decision","PostgreSQL Primary Database","PostgreSQL selected as the transactional system of record",["Relational integrity for orders and payments","Extensions used for geo queries"],["Postgres choice"],0.7,"2021-01-10T00:00:00Z",""),
 node("decision:mongodb_prototype","Decision","MongoDB Prototype Database","Prototype document store abandoned after pilot",["Pilot ran two months in 2020","Migrated back to PostgreSQL"],["Mongo prototype"],0.3,"2020-06-01T00:00:00Z","2020-12-31T00:00:00Z"),
 node("decision:api_versioning","Decision","API Versioning Policy","URI major versioning for public APIs",["Path prefix v1 v2","Old major version supported 12 months"],["Wersjonowanie API"],0.6,"2022-02-01T00:00:00Z",""),
 node("decision:locker_first","Decision","Locker-First Delivery Strategy","Prefer locker delivery over doorstep attempts",["Reduces failed attempts by design","Locker density target per city district"],["Strategia paczkomatowa"],0.7,"2022-05-20T00:00:00Z",""),
 node("rule:max_delivery_attempts","Rule","Maximum Delivery Attempts","Cap on doorstep delivery tries before redirection",["Three attempts then automatic locker redirect","Attempts counted per shipment"],["Limit prob doreczenia"],0.7),
 node("rule:cod_value_limit","Rule","COD Value Limit","Maximum declared value for cash on delivery",["2000 PLN cap for COD shipments","Above cap requires prepayment"],["Limit pobrania"],0.6),
 node("rule:weight_limits","Rule","Weight and Size Limits","Physical limits for handled parcels",["Max 30 kg and 300 cm girth","Oversize routed to pallet network"],["Limity wagowe"],0.6),
 node("rule:gdpr_retention","Rule","GDPR Data Retention","Retention periods for personal tracking data",["Tracking identifiers anonymised after 12 months","Proof photos deleted after statutory period"],["Retencja RODO"],0.7),
 node("convention:event_naming","Convention","Event Naming Convention","Domain event naming format",["Past tense dotted names shipment.delivered.v1","Schema version suffix mandatory"],["Nazewnictwo zdarzen"],0.5),
 node("convention:error_codes","Convention","API Error Code Convention","Machine readable error identifiers",["Problem JSON with stable type URIs","Error code catalog versioned"],["Kody bledow API"],0.5),
 node("feature:live_map","Feature","Live Courier Map","Recipient view of courier position on a map",["Position refreshed every 15 seconds"],["Mapa kuriera"],0.3),
 node("feature:carbon_footprint","Feature","Carbon Footprint Estimate","Estimated CO2 emission per shipment",["Computed from route distance"],["Slad weglowy"],0.2),
 node("bug:locker_pin_race","Bug","Locker PIN Race Condition","Concurrent pickup scans could release a compartment twice",["Fixed by single-use PIN tokens","Regression test added in locker service"],["Race pin"],0.5),
]

edges = [
 edge("interface:api_gateway","ROUTES_TO","service:order_service"),
 edge("interface:api_gateway","ROUTES_TO","service:tracking_service"),
 edge("interface:api_gateway","ROUTES_TO","service:payment_service"),
 edge("interface:api_gateway","ROUTES_TO","service:locker_service"),
 edge("interface:api_gateway","PROTECTED_BY","service:auth_service"),
 edge("service:order_service","STORED_IN","datastore:orders_db"),
 edge("service:order_service","PUBLISHES","interface:event_bus"),
 edge("service:order_service","USES","service:address_validator"),
 edge("service:order_service","USES","service:pricing_service"),
 edge("service:tracking_service","READS_FROM","datastore:tracking_event_store"),
 edge("service:tracking_projector","READS_FROM","interface:event_bus"),
 edge("service:tracking_projector","WRITES_TO","datastore:tracking_event_store"),
 edge("interface:parcel_tracking_api","USES","service:tracking_service"),
 edge("service:locker_service","USES","service:notification_service"),
 edge("service:locker_service","HAS","concept:locker_compartment"),
 edge("service:payment_service","PUBLISHES","interface:event_bus"),
 edge("service:payment_service","USES","service:auth_service"),
 edge("service:notification_service","SUBSCRIBES_TO","interface:event_bus"),
 edge("service:route_optimizer","USES","service:geocoder"),
 edge("service:geocoder","CACHED_IN","datastore:redis_cache"),
 edge("service:address_validator","USES","service:geocoder"),
 edge("interface:driver_api","USES","service:tracking_service"),
 edge("interface:driver_api","STORED_IN","datastore:session_store"),
 edge("interface:customer_webhook","SUBSCRIBES_TO","interface:event_bus"),
 edge("service:pricing_service","USES","concept:tariff_zone"),
 edge("service:returns_service","USES","service:label_service"),
 edge("service:label_service","STORED_IN","datastore:object_storage"),
 edge("concept:shipment","HAS","concept:shipping_label"),
 edge("concept:shipment","TRACKED_BY","concept:tracking_status"),
 edge("concept:parcel_locker","OFFERS","concept:locker_compartment"),
 edge("process:delivery_attempt","PRODUCES","concept:proof_of_delivery"),
 edge("process:failed_delivery","TRIGGERS","rule:max_delivery_attempts"),
 edge("process:failed_delivery","REDIRECTS_TO","concept:parcel_locker"),
 edge("process:returns_flow","USES","service:returns_service"),
 edge("process:peak_season_scaling","SCALES","concept:sortation_hub"),
 edge("decision:kafka_event_bus","REPLACES","decision:rabbitmq_event_bus"),
 edge("decision:postgres_primary_db","REPLACES","decision:mongodb_prototype"),
 edge("concept:cod_shipment","LIMITED_BY","rule:cod_value_limit"),
 edge("concept:shipment","LIMITED_BY","rule:weight_limits"),
 edge("concept:tracking_status","GOVERNED_BY","rule:gdpr_retention"),
 edge("interface:event_bus","FOLLOWS","convention:event_naming"),
 edge("interface:api_gateway","FOLLOWS","convention:error_codes"),
 edge("interface:api_gateway","FOLLOWS","decision:api_versioning"),
 edge("service:tracking_service","INDEXED_IN","datastore:search_index"),
 edge("concept:courier","USES","interface:driver_api"),
 edge("concept:sla","MEASURES","process:delivery_attempt"),
 edge("bug:locker_pin_race","AFFECTS","service:locker_service"),
]

notes = [
 note("note:locker_firmware_rollback","service:locker_service","Locker door actuator firmware 4.2 was rolled back after torque faults; staged rollout resumes with per-terminal canary",["firmware","rollback"]),
 note("note:tracking_polling_budget","service:tracking_service","Support asked to reduce polling cadence during peak season to protect the event store",["polling","peak"]),
 note("note:payment_webhook_replay","service:payment_service","PayNord webhook replays caused duplicate charges until idempotency keys were enforced on retries",["webhook","idempotency"]),
 note("note:kafka_retention_incident","interface:event_bus","Topic retention was shortened accidentally during the cluster upgrade; replay window shrank to one day",["kafka","retention"]),
 note("note:postgres_partition_prune","datastore:orders_db","Monthly partitions keep reporting queries fast; pruning job runs on the first Sunday",["postgres","partition"]),
 note("note:redis_failover_drill","datastore:redis_cache","Quarterly failover drill showed geocoder cache warm-up takes about ten minutes",["redis","failover"]),
 note("note:label_printer_drift","service:label_service","Warehouse printers drift after firmware updates; ZPL calibration page must be printed weekly",["printer","zpl"]),
 note("note:webhook_backoff_policy","interface:customer_webhook","Seller endpoints in maintenance mode receive backoff retries for a full day before DLQ",["webhook","backoff"]),
 note("note:cod_cash_reconciliation","concept:cod_shipment","Courier cash is reconciled weekly against payment service settlements",["cod","reconciliation"]),
 note("note:sortation_scan_gap","concept:sortation_hub","Second conveyor scan was missing on lane 4 during the night sort audit",["sortation","audit"]),
 note("note:sla_credit_batch","concept:sla","SLA credits are batched monthly; finance requested per-shipment evidence links",["sla","credits"]),
 note("note:onboarding_handheld","process:courier_onboarding","New handhelds arrive without the scanning profile; enrolment checklist updated",["onboarding","handheld"]),
]

graph = {"metadata": {"name": "project-memory-architecture", "schema_version": 1, "version": "1.0",
                      "description": "Synthetic architecture corpus for retrieval evaluation (fixture_version=project-memory/architecture/v1).",
                      "node_count": len(nodes), "edge_count": len(edges)},
         "nodes": nodes, "edges": edges, "notes": notes}

cases = [
 ("exact_id_locker","exact","service:locker_service",["service:locker_service"],"Exact stored ID must land on the locker service."),
 ("exact_id_orders_db","exact","datastore:orders_db",["datastore:orders_db"],"Exact stored ID for the orders database."),
 ("exact_name_gateway","exact","API Gateway",["interface:api_gateway"],"Unambiguous exact name."),
 ("alias_polish_locker","alias","Paczkomaty",["service:locker_service"],"Polish alias of the locker service."),
 ("alias_brama","alias","Brama API",["interface:api_gateway"],"Polish alias (gate) of the API gateway."),
 ("alias_magistrala","alias","Magistrala zdarzen",["interface:event_bus"],"Polish alias of the event bus."),
 ("typo_notification","typo","notificaton servce",["service:notification_service"],"Misspelled service name, fuzzy expected."),
 ("typo_geokoder","typo","geokder",["service:geocoder"],"Transposed letters in the Polish alias geokoder."),
 ("fact_idempotency","fact","idempotency key charge payment",["service:payment_service"],"Terms only in the payment fact about idempotency keys."),
 ("fact_rate_limit","fact","rate limit 1000 requests JWT",["interface:api_gateway"],"Gateway facts hold the rate limit and JWT terms."),
 ("fact_gdpr","fact","tracking identifiers anonymised 12 months",["rule:gdpr_retention"],"GDPR retention duration lives in the rule fact."),
 ("note_firmware","note","actuator firmware torque rollback",["service:locker_service"],"Terms occur only in the locker firmware note."),
 ("note_partition","note","monthly partitions reporting queries pruning",["datastore:orders_db"],"Terms occur only in the orders-db partition note."),
 ("rel_payment_bus","relationship","payment idempotency publishes event bus",["service:payment_service"],"Fact term plus publishing relation to the event bus."),
 ("rel_tracking_event","relationship","tracking read model event stream replay",["service:tracking_projector"],"Relationship context: projector reads the event stream."),
 ("rel_geocoder_cache","relationship","geocoder cache redis address coordinates",["service:geocoder"],"Geocoder node owns coordinates; Redis is its cache neighbor."),
 ("multi_tracking","multi","tracking",["service:tracking_service","service:tracking_projector","interface:parcel_tracking_api","datastore:tracking_event_store","concept:tracking_status"],"Similar-name cluster: all tracking nodes are relevant."),
 ("multi_delivery_fail","multi","failed delivery attempts locker redirect",["process:failed_delivery","rule:max_delivery_attempts","process:delivery_attempt"],"Failed-delivery workflow, its rule and the attempt process."),
 ("temporal_kafka","temporal","Kafka event bus decision replay retention",["decision:kafka_event_bus"],"Current decision node carries the replay rationale."),
 ("temporal_rabbitmq","temporal","RabbitMQ event bus replaced",["decision:rabbitmq_event_bus"],"Obsolete decision retrievable by its own name."),
 ("fact_cod_limit","fact","COD max declared value prepayment",["rule:cod_value_limit"],"COD cap plus prepayment rule fact."),
 ("alias_pobranie","alias","Pobranie",["concept:cod_shipment"],"Polish alias for cash on delivery."),
]

golden = {"fixture_version": "project-memory/architecture/v1", "graph": "project-memory-architecture", "k": 5,
          "cases": [{"id": i, "kind": k, "query": q, "expected": e, "rationale": r} for i,k,q,e,r in cases],
          "no_match": [
            {"id":"neg_crypto","query":"kryptowaluta blockchain"},
            {"id":"neg_nonsense","query":"zzzqqq xyzzy"},
            {"id":"neg_cytology","query":"zygote plasmolyse"},
            {"id":"neg_botany","query":"xylem phloem cambium"},
            {"id":"neg_linguistics","query":"onomatopoeia sesquipedalian"}]}

with open(os.path.join(HERE,"graph.json"),"w") as f: json.dump(graph,f,indent=2,ensure_ascii=False); f.write("\n")
with open(os.path.join(HERE,"golden.json"),"w") as f: json.dump(golden,f,indent=2,ensure_ascii=False); f.write("\n")
aliases = sum(len(n["properties"]["alias"]) for n in nodes)
print(f"nodes={len(nodes)} edges={len(edges)} notes={len(notes)} aliases={aliases} alias_nodes={sum(1 for n in nodes if n['properties']['alias'])} cases={len(cases)}")
