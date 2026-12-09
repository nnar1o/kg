#!/usr/bin/env python3
"""Generate the decisions corpus (graph.json + golden.json).
Invented content for GreenCart, a synthetic grocery delivery platform with a
decision history: obsolete decisions carry valid_to dates and REPLACES edges.
Run: python3 gen.py
"""
import json, os
HERE = os.path.dirname(os.path.abspath(__file__))
T = "2026-01-01T00:00:00Z"

def node(id_, type_, name, desc, facts, alias, imp=0.5, created=T, vf="", vt=""):
    return {"id": id_, "type": type_, "name": name,
            "properties": {"description": desc, "domain_area": "decisions",
                           "provenance": "U", "confidence": 0.9, "created_at": created,
                           "importance": imp, "key_facts": facts, "alias": alias,
                           "valid_from": vf, "valid_to": vt},
            "source_files": ["docs/decisions-log.md"]}

def edge(s, r, t): return {"source_id": s, "relation": r, "target_id": t}
def note(id_, node_id, body, tags):
    return {"id": id_, "node_id": node_id, "body": body, "tags": tags,
            "author": "fixture", "created_at": T, "provenance": "U",
            "source_files": ["docs/decisions-log.md"]}

D = [
    ("decision:monolith_architecture","Decision","Monolith Architecture","Single deployable application for the whole platform","Operated 2020 to mid 2021","Monolit",["Monolit"],0.4,"2020-01-01T00:00:00Z","2021-06-30T00:00:00Z"),
    ("decision:microservices_architecture","Decision","Microservices Architecture","Independent services deployed separately","Adopted after monolith scaling limits","Mikroserwisy",["Mikroserwisy"],0.8,"2021-07-01T00:00:00Z",""),
    ("decision:mysql_orders_db","Decision","MySQL Legacy Orders Database","Legacy relational store for orders","Ran until end of 2020","Baza MySQL",["Stara baza"],0.3,"2019-02-01T00:00:00Z","2020-12-31T00:00:00Z"),
    ("decision:postgres_orders_db","Decision","PostgreSQL Orders Database","Current system of record for orders","JSONB used for flexible basket payloads","Baza Postgres",["Baza zamowien"],0.8,"2021-01-15T00:00:00Z",""),
    ("decision:file_sessions","Decision","File Based Sessions","Login sessions stored as files on disk","Broke under horizontal scaling","Sesje plikowe",["Sesje na plikach"],0.3,"2019-05-01T00:00:00Z","2020-06-30T00:00:00Z"),
    ("decision:redis_sessions","Decision","Redis Sessions","Sessions kept in the shared cache tier","TTL thirty minutes sliding","Sesje Redis",["Sesje w Redis"],0.7,"2020-07-01T00:00:00Z",""),
    ("decision:sqs_event_queue","Decision","SQS Event Queue","Domain events delivered through SQS queues","Ordered delivery not guaranteed","Kolejka SQS",["Zdarzenia SQS"],0.4,"2020-03-01T00:00:00Z","2022-06-30T00:00:00Z"),
    ("decision:kafka_event_streaming","Decision","Kafka Event Streaming","Event streaming backbone with retained topics","Replay window fourteen days retention","Streaming Kafka",["Kafka zdarzenia"],0.8,"2022-07-01T00:00:00Z",""),
    ("decision:rest_partner_api","Decision","REST Partner API","Initial partner integration over REST endpoints","Versioned by URL major number","API REST",["Rest partnerzy"],0.4,"2021-03-01T00:00:00Z","2022-12-31T00:00:00Z"),
    ("decision:graphql_partner_api","Decision","GraphQL Partner API","Partner queries through a GraphQL gateway","Schema versioned quarterly","API GraphQL",["GraphQL partnerzy"],0.7,"2023-01-01T00:00:00Z",""),
    ("decision:react_native_mobile","Decision","React Native Mobile App","First cross platform mobile application","Hot reload slowed release trains","Aplikacja RN",["Mobilna RN"],0.4,"2020-09-01T00:00:00Z","2023-03-31T00:00:00Z"),
    ("decision:kotlin_multiplatform_mobile","Decision","Kotlin Multiplatform Mobile","Shared Kotlin code for both mobile stores","Native UI per platform retained","Aplikacja KMP",["Mobilna KMP"],0.7,"2023-04-01T00:00:00Z",""),
    ("decision:rule_based_pricing","Decision","Rule Based Pricing","Hand written business rules for promotions","Rule conflicts grew with campaigns","Ceny regulowe",["Cennik regulowy"],0.4,"2020-04-01T00:00:00Z","2023-09-30T00:00:00Z"),
    ("decision:ml_pricing_engine","Decision","ML Pricing Engine","Learned model proposes promotion prices","Human approval above threshold, guardrail override","Wycena ML",["Silnik cenowy ML"],0.7,"2023-10-01T00:00:00Z",""),
    ("decision:multi_step_checkout","Decision","Multi Step Checkout","Four page checkout wizard","Abandonment concentrated on step three","Koszyk krokowy",["Kasa krokowa"],0.4,"2020-06-01T00:00:00Z","2022-08-31T00:00:00Z"),
    ("decision:single_page_checkout","Decision","Single Page Checkout","One page checkout with inline validation","Conversion uplift measured at rollout","Koszyk jednostronicowy",["Kasa jednopage"],0.7,"2022-09-01T00:00:00Z",""),
]

def mk(d):
    # Tuple: (id, type, name, desc, fact, label, alias_list, imp, valid_from[, valid_to])
    alias = next(x for x in d if isinstance(x, list))
    imp = next(x for x in d if isinstance(x, float))
    dates = [x for x in d if isinstance(x, str) and "T" in x]
    if len(dates) >= 2:
        created, vf, vt = dates[0], dates[0], dates[1]
    elif len(dates) == 1:
        created, vf, vt = dates[0], dates[0], ""
    else:
        created, vf, vt = T, "", ""
    return node(d[0], d[1], d[2], d[3], [d[4]], alias, imp, created, vf, vt)

nodes = [mk(d) for d in D]

nodes += [
 node("service:checkout_service","Interface","Checkout Service","Runs the checkout flow for grocery orders",["Inline address validation at payment step","Step telemetry identifies abandonment"],["Koszyk usluga"],0.8),
 node("service:catalog_service","Interface","Catalog Service","Product catalogue and prices",["Price read from the pricing engine cache","Substitution flags per category"],["Katalog"],0.7),
 node("service:cart_service","Interface","Cart Service","Shopping basket management",["Basket survives login merge","Expiry after fourteen days idle"],["Koszyk"],0.7),
 node("service:delivery_service","Interface","Delivery Service","Assigns delivery slots to orders",["Slot capacity from the dark store roster"],["Dostawy usluga"],0.7),
 node("service:driver_dispatch","Interface","Driver Dispatch","Assigns drivers to picking routes",["Route optimisation every fifteen minutes"],["Dyspozytor"],0.6),
 node("service:notification_hub","Interface","Notification Hub","Push email and SMS to customers",["Template localisation per locale"],["Powiadomienia hub"],0.6),
 node("service:search_service","Interface","Search Service","Product search for the storefront",["Typo tolerant ranking","Synonyms for Polish product names"],["Wyszukiwarka"],0.6),
 node("service:recommendation_engine","Interface","Recommendation Engine","Suggests additions to the basket",["Model retrained nightly","Guardrail max three suggestions"],["Rekomendacje"],0.5),
 node("service:inventory_service","Interface","Inventory Service","Stock levels per dark store",["Reserved stock held for thirty minutes"],["Magazyn usluga"],0.7),
 node("service:payment_orchestrator","Interface","Payment Orchestrator","Coordinates payment providers at checkout",["Provider routing by basket value"],["Platnosci orkiestrator"],0.7),
 node("interface:partner_api","Interface","Partner API","External partner integration surface",["GraphQL gateway in front","Rate limits per partner"],["API partnerow"],0.6),
 node("interface:customer_app_api","Interface","Customer App API","Backend for mobile applications",["KMP client with cached auth tokens"],["API aplikacji"],0.6),
 node("datastore:orders_store","DataStore","Orders Store","PostgreSQL orders persistence",["Partitioned by month","Read replicas in two zones"],["Baza sklepu"],0.7),
 node("datastore:catalog_store","DataStore","Catalog Store","Product and price documents",["Rebuilt from feeds hourly"],["Baza katalogu"],0.5),
 node("datastore:cache_tier","DataStore","Cache Tier","Redis cache for sessions and hot keys",["Session keys share the tier","Memory bound alerts at eighty percent"],["Warstwa cache"],0.6),
 node("datastore:message_broker","DataStore","Message Broker","Kafka topics for domain events",["Retention fourteen days","Dead letter topics per service"],["Broker wiadomosci"],0.7),
 node("datastore:analytics_warehouse","DataStore","Analytics Warehouse","Reporting copies of orders and clicks",["Nightly batch load","Personal data pseudonymised"],["Hurtownia danych"],0.4),
 node("concept:grocery_basket","Concept","Grocery Basket","The customer basket being checked out",["Weight limits per carrier","Chilled goods flagged separately"],["Koszyk zakupowy"],0.6),
 node("concept:delivery_slot","Concept","Delivery Slot","Bookable delivery time window",["Slots released seven days ahead","Capacity rule enforced at booking"],["Slot dostawy"],0.7),
 node("concept:picking_route","Concept","Picking Route","Warehouse walk path for an order",["Batched by neighbouring orders"],["Trasa kompletacji"],0.5),
 node("concept:substitution_policy","Concept","Substitution Policy","What happens when an item is unavailable",["Customer pre approves substitutes","Refund difference automatic"],["Zasady zamiennikow"],0.6),
 node("concept:cold_chain","Concept","Cold Chain","Temperature control for groceries",["Sensors every fifteen minutes","Breach quarantines the tote"],["Lancuch chlodniczy"],0.6),
 node("concept:loyalty_program","Concept","Loyalty Program","Points for repeat customers",["Points expire yearly","Double points on promotions"],["Program lojalnosciowy"],0.5),
 node("concept:promo_code","Concept","Promo Code","Discount voucher applied at checkout",["Single use per customer","Engine evaluates stacking"],["Kod rabatowy"],0.5),
 node("concept:minimum_basket","Concept","Minimum Basket","Smallest order value accepted",["Value fixed by city zone"],["Minimalny koszyk"],0.5),
 node("concept:dark_store","Concept","Dark Store","Picking only warehouse without walk in customers",["Roster drives slot capacity"],["Magazyn ciemny"],0.6),
 node("concept:office_plants","Concept","Office Plants","Watering rota for office plants",["Plants watered on Mondays"],["Rosliny biurowe"],0.1),
 node("concept:parking_permits","Concept","Parking Permits","Staff parking allocation",["Permits renewed yearly"],["Przepustki"],0.1),
 node("process:order_picking","Process","Order Picking","Picking a basket in the dark store",["Scan verified per item","Substitutions noted in handset"],["Kompletacja"],0.7),
 node("process:order_fulfilment","Process","Order Fulfilment","From payment to handover",["Driver handover scan closes the loop"],["Realizacja zamowien"],0.7),
 node("process:driver_handover","Process","Driver Handover","Totes passed to the driver",["Seal numbers recorded","Cold totes loaded last"],["Przekazanie kierowcy"],0.6),
 node("process:returns_handling","Process","Returns Handling","Customer returns of groceries",["Perishables collected same day"],["Obsluga zwrotow"],0.5),
 node("rule:delivery_slot_capacity","Rule","Delivery Slot Capacity","Maximum orders per slot",["Capacity from roster size","Overrides need ops approval"],["Limit slotow"],0.7),
 node("rule:minimum_basket_value","Rule","Minimum Basket Value","Order threshold rule",["Fee waived above threshold","Zone dependent value"],["Prog koszyka"],0.6),
 node("rule:substitution_allowed_items","Rule","Substitution Allowed Items","Categories eligible for substitution",["Alcohol never substituted","Pharmacy items excluded"],["Zamiana dozwolona"],0.6),
 node("rule:alcohol_age_verification","Rule","Alcohol Age Verification","Age check for alcohol delivery",["Verified at handover","Refusal documented in driver app"],["Weryfikacja wieku"],0.7),
 node("convention:api_error_format","Convention","API Error Format","Uniform error payloads",["Problem JSON bodies","Stable error codes catalogued"],["Format bledow"],0.5),
 node("convention:event_schema_naming","Convention","Event Schema Naming","Topic and schema naming rules",["Domain dotted names","Schema registry checks compatibility"],["Nazwy schematow"],0.5),
 node("feature:one_click_reorder","Feature","One Click Reorder","Repeat last basket button",["Adds previous basket items"],["Ponowienie zamowienia"],0.3),
 node("bug:slot_double_booking","Bug","Delivery Slot Double Booking","Same slot capacity exceeded twice",["Seasonal peak race in slot allocation","Fixed with optimistic locking"],["Podwojna rezerwacja"],0.7),
]

edges = [
 edge("decision:microservices_architecture","REPLACES","decision:monolith_architecture"),
 edge("decision:postgres_orders_db","REPLACES","decision:mysql_orders_db"),
 edge("decision:redis_sessions","REPLACES","decision:file_sessions"),
 edge("decision:kafka_event_streaming","REPLACES","decision:sqs_event_queue"),
 edge("decision:graphql_partner_api","REPLACES","decision:rest_partner_api"),
 edge("decision:kotlin_multiplatform_mobile","REPLACES","decision:react_native_mobile"),
 edge("decision:ml_pricing_engine","REPLACES","decision:rule_based_pricing"),
 edge("decision:single_page_checkout","REPLACES","decision:multi_step_checkout"),
 edge("service:checkout_service","GOVERNED_BY","decision:single_page_checkout"),
 edge("service:checkout_service","USES","service:payment_orchestrator"),
 edge("service:checkout_service","USES","concept:promo_code"),
 edge("service:cart_service","STORED_IN","datastore:cache_tier"),
 edge("service:catalog_service","READS_FROM","datastore:catalog_store"),
 edge("service:catalog_service","USES","decision:ml_pricing_engine"),
 edge("service:delivery_service","ENFORCES","rule:delivery_slot_capacity"),
 edge("service:delivery_service","USES","concept:delivery_slot"),
 edge("service:driver_dispatch","ASSIGNS","concept:picking_route"),
 edge("service:notification_hub","SUBSCRIBES_TO","datastore:message_broker"),
 edge("service:search_service","INDEXES","datastore:catalog_store"),
 edge("service:recommendation_engine","SUGGESTS_TO","concept:grocery_basket"),
 edge("service:inventory_service","RESERVES_FOR","concept:dark_store"),
 edge("service:payment_orchestrator","STORED_IN","datastore:orders_store"),
 edge("interface:partner_api","EXPOSES","decision:graphql_partner_api"),
 edge("interface:customer_app_api","USES","decision:kotlin_multiplatform_mobile"),
 edge("datastore:orders_store","STORED_IN","decision:postgres_orders_db"),
 edge("datastore:cache_tier","HOSTS","decision:redis_sessions"),
 edge("datastore:message_broker","IMPLEMENTS","decision:kafka_event_streaming"),
 edge("concept:delivery_slot","LIMITED_BY","rule:delivery_slot_capacity"),
 edge("concept:grocery_basket","LIMITED_BY","rule:minimum_basket_value"),
 edge("concept:substitution_policy","LIMITED_BY","rule:substitution_allowed_items"),
 edge("concept:promo_code","EVALUATED_BY","decision:ml_pricing_engine"),
 edge("process:order_picking","USES","concept:picking_route"),
 edge("process:order_fulfilment","INCLUDES","process:driver_handover"),
 edge("process:returns_handling","USES","concept:substitution_policy"),
 edge("bug:slot_double_booking","AFFECTS","service:delivery_service"),
 edge("concept:cold_chain","MONITORED_IN","process:driver_handover"),
 edge("service:checkout_service","FOLLOWS","convention:api_error_format"),
 edge("datastore:message_broker","FOLLOWS","convention:event_schema_naming"),
 edge("concept:loyalty_program","APPLIES_AT","service:checkout_service"),
 edge("rule:alcohol_age_verification","APPLIES_TO","process:driver_handover"),
]

notes = [
 note("note:monolith_exit_criteria","decision:monolith_architecture","Exit criteria were two failed scaling rehearsals before the peak season",["monolith","scaling"]),
 note("note:mysql_migration_window","decision:mysql_orders_db","Migration ran over one weekend with dual writes from the legacy writer",["mysql","migration"]),
 note("note:file_session_lockups","decision:file_sessions","File sessions caused lockups when two instances served the same user",["sessions","lockup"]),
 note("note:sqs_ordering_incident","decision:sqs_event_queue","Out of order events shipped items before payment confirmation",["sqs","ordering"]),
 note("note:rest_versioning_pain","decision:rest_partner_api","Partners pinned old REST versions years after deprecation notices",["rest","versioning"]),
 note("note:rn_release_trains","decision:react_native_mobile","Release trains slipped because native modules broke the shared build",["react native","build"]),
 note("note:pricing_rule_conflicts","decision:rule_based_pricing","Campaign rules conflicted on stacking order during the spring promotion",["pricing","conflicts"]),
 note("note:checkout_step3_drop","decision:multi_step_checkout","Drop off concentrated on the address step of the wizard",["checkout","abandonment"]),
 note("note:kafka_replay_need","decision:kafka_event_streaming","A pricing bug needed fourteen days of replay to rebuild baskets",["kafka","replay"]),
 note("note:redis_ttl_choice","decision:redis_sessions","Thirty minute sliding TTL matched the average grocery session length",["redis","ttl"]),
 note("note:graphql_schema_cadence","decision:graphql_partner_api","Quarterly schema releases with deprecation windows for partners",["graphql","schema"]),
 note("note:kmp_native_ui","decision:kotlin_multiplatform_mobile","Teams kept native screens while sharing cart and checkout logic",["kmp","native"]),
]

graph = {"metadata": {"name": "project-memory-decisions", "schema_version": 1, "version": "1.0",
                      "description": "Synthetic decisions corpus for retrieval evaluation (fixture_version=project-memory/decisions/v1).",
                      "node_count": len(nodes), "edge_count": len(edges)},
         "nodes": nodes, "edges": edges, "notes": notes}

cases = [
 ("exact_id_postgres","exact","decision:postgres_orders_db",["decision:postgres_orders_db"],"Exact stored ID of the Postgres decision."),
 ("exact_id_kafka","exact","decision:kafka_event_streaming",["decision:kafka_event_streaming"],"Exact stored ID of the Kafka decision."),
 ("exact_id_kmp","exact","decision:kotlin_multiplatform_mobile",["decision:kotlin_multiplatform_mobile"],"Exact stored ID of the KMP decision."),
 ("alias_pg","alias","Baza Postgres",["decision:postgres_orders_db"],"Polish alias of the Postgres decision."),
 ("alias_mikro","alias","Mikroserwisy",["decision:microservices_architecture"],"Polish alias of the microservices decision."),
 ("alias_monolit","alias","Monolit",["decision:monolith_architecture"],"Polish alias of the obsolete monolith decision."),
 ("typo_graphql","typo","GraphGL partner gateway",["decision:graphql_partner_api"],"Transposed letters in GraphQL."),
 ("typo_kotln","typo","kotln multiplatform mobile",["decision:kotlin_multiplatform_mobile"],"Missing letter in Kotlin."),
 ("fact_postgres_jsonb","fact","JSONB flexible basket payloads system record orders",["decision:postgres_orders_db"],"Postgres facts carry JSONB rationale."),
 ("fact_kafka_replay","fact","replay window fourteen days retained topics",["decision:kafka_event_streaming"],"Kafka retention fact is the replay rationale."),
 ("fact_ml_guardrail","fact","human approval threshold guardrail override price",["decision:ml_pricing_engine"],"ML pricing guardrail fact."),
 ("note_sqs_ordering","note","out of order events shipped items before payment confirmation",["decision:sqs_event_queue"],"Terms occur only in the SQS note."),
 ("note_lockup","note","file sessions lockups two instances same user",["decision:file_sessions"],"Terms occur only in the file sessions note."),
 ("rel_micro_monolith","relationship","microservices replaces monolith scaling limits",["decision:microservices_architecture"],"Current decision plus replaced neighbor name."),
 ("rel_pg_mysql","relationship","PostgreSQL replaces MySQL legacy orders",["decision:postgres_orders_db"],"Current decision plus obsolete predecessor name."),
 ("temporal_micro","temporal","independent services deployed separately adopted",["decision:microservices_architecture"],"Current architecture decision rationale."),
 ("temporal_redis","temporal","sessions shared cache tier sliding expiry",["decision:redis_sessions"],"Current sessions decision."),
 ("temporal_graphql","temporal","partner queries GraphQL gateway schema quarterly",["decision:graphql_partner_api"],"Current partner API decision."),
 ("temporal_kmp","temporal","shared Kotlin code both mobile stores native screens",["decision:kotlin_multiplatform_mobile"],"Current mobile decision."),
 ("temporal_ml","temporal","learned model proposes promotion prices",["decision:ml_pricing_engine"],"Current pricing decision."),
 ("multi_pricing","multi","pricing engine rules promotions conflicts",["decision:rule_based_pricing","decision:ml_pricing_engine"],"Obsolete rules plus current ML engine."),
 ("multi_mobile","multi","mobile app cross platform native shared code",["decision:react_native_mobile","decision:kotlin_multiplatform_mobile"],"Obsolete RN plus current KMP."),
 ("multi_events","multi","event queue streaming broker topics ordering",["decision:sqs_event_queue","decision:kafka_event_streaming"],"Obsolete SQS plus current Kafka."),
 ("multi_checkout","multi","checkout page wizard conversion abandonment",["decision:multi_step_checkout","decision:single_page_checkout"],"Obsolete wizard plus current checkout."),
 ("multi_db_migration","multi","database migration legacy current orders record",["decision:mysql_orders_db","decision:postgres_orders_db"],"Obsolete MySQL plus current PostgreSQL decision."),
]

DECISIONS = [d[0] for d in D]
OBSOLETE = [d[0] for d in D if d[-1]]
CURRENT = [d[0] for d in D if not d[-1]]

golden = {"fixture_version": "project-memory/decisions/v1", "graph": "project-memory-decisions",
          "cases": [{"id": i, "kind": k, "query": q, "expected": e, "rationale": r} for i,k,q,e,r in cases],
          "no_match": [
            {"id":"neg_crypto","query":"kryptowaluta blockchain"},
            {"id":"neg_nonsense","query":"zzzqqq xyzzy"},
            {"id":"neg_cytology","query":"zygote plasmolyse"},
            {"id":"neg_botany","query":"sajgon wezyr"},
            {"id":"neg_nonsense2","query":"walrus kayak igloo"}],
          "workflow": [
            {"id":"kql_decisions_all","kind":"kql","query":"node type=Decision","expected_ids":sorted(DECISIONS)},
            {"id":"kql_decisions_kafka","kind":"kql","query":"node type=Decision name~Kafka","expected_ids":["decision:kafka_event_streaming"]},
            {"id":"kql_neighbors_microservices","kind":"kql","query":"neighbors id=decision:microservices_architecture","expected_ids":["decision:microservices_architecture","decision:monolith_architecture"]},
            {"id":"kql_neighbors_postgres_store","kind":"kql","query":"neighbors id=datastore:orders_store","expected_ids":["datastore:orders_store","service:payment_orchestrator","decision:postgres_orders_db"]},
            {"id":"review_expired_2025","kind":"review","as_of":"2025-01-01T00:00:00Z","expect_code":"expired_validity","expect_nodes":sorted(OBSOLETE)},
            {"id":"review_asof_2021","kind":"review","as_of":"2021-01-01T00:00:00Z","expect_code":"expired_validity",
             "expect_nodes":["decision:mysql_orders_db","decision:file_sessions"],
             "expect_absent_nodes":["decision:monolith_architecture","decision:rest_partner_api","decision:sqs_event_queue"]}
          ]}

with open(os.path.join(HERE,"graph.json"),"w") as f: json.dump(graph,f,indent=2,ensure_ascii=False); f.write("\n")
with open(os.path.join(HERE,"golden.json"),"w") as f: json.dump(golden,f,indent=2,ensure_ascii=False); f.write("\n")
aliases = sum(len(n["properties"]["alias"]) for n in nodes)
print(f"nodes={len(nodes)} edges={len(edges)} notes={len(notes)} aliases={aliases} cases={len(cases)} decisions={len(DECISIONS)} obsolete={len(OBSOLETE)} current={len(CURRENT)}")
print("obsolete:", OBSOLETE)