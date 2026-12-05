//! Skill vocabulary: canonical name + aliases. Matching is token/phrase based with word boundaries,
//! so "go" only matches as a standalone token and "java" does not match "javascript".

use once_cell::sync::Lazy;
use regex::Regex;
use std::collections::{BTreeSet, HashMap};

// (canonical, aliases...)
const VOCAB: &[&[&str]] = &[
    &["rust"], &["go", "golang"], &["python"], &["java"], &["kotlin"], &["swift"], &["c++", "cpp"], &["c#", "csharp"], &["c"], &["ruby"], &["php"], &["scala"], &["elixir"], &["haskell"], &["dart"], &["lua"], &["perl"], &["r"], &["solidity"], &["sql"], &["bash", "shell scripting"],
    &["javascript", "js", "ecmascript"], &["typescript", "ts"], &["react", "react.js", "reactjs"], &["next.js", "nextjs"], &["vue", "vue.js", "vuejs"], &["angular", "angularjs"], &["svelte"], &["node.js", "nodejs", "node"], &["express", "express.js"], &["nestjs", "nest.js"], &["html", "html5"], &["css", "css3"], &["tailwind", "tailwindcss", "tailwind css"], &["redux"], &["graphql"], &["rest", "restful", "rest api", "rest apis"], &["grpc"], &["websocket", "websockets"], &["webpack"], &["vite"],
    &["django"], &["flask"], &["fastapi"], &["spring", "spring boot", "springboot"], &["rails", "ruby on rails"], &["laravel"], &[".net", "dotnet", "asp.net"], &["axum"], &["actix", "actix-web"], &["tokio"], &["tauri"], &["electron"],
    &["postgresql", "postgres", "psql"], &["mysql"], &["mongodb", "mongo"], &["redis"], &["sqlite"], &["elasticsearch", "opensearch"], &["kafka"], &["rabbitmq"], &["cassandra"], &["dynamodb"], &["snowflake"], &["bigquery"], &["clickhouse"], &["prisma"], &["sqlx"], &["supabase"], &["firebase"],
    &["docker", "containers"], &["kubernetes", "k8s"], &["terraform"], &["ansible"], &["aws", "amazon web services"], &["gcp", "google cloud"], &["azure"], &["linux"], &["git"], &["github actions"], &["ci/cd", "cicd", "continuous integration"], &["jenkins"], &["prometheus"], &["grafana"], &["opentelemetry", "otel"], &["datadog"], &["nginx"], &["serverless", "lambda"],
    &["machine learning", "ml"], &["deep learning"], &["pytorch"], &["tensorflow"], &["scikit-learn", "sklearn"], &["pandas"], &["numpy"], &["spark", "pyspark"], &["airflow"], &["dbt"], &["llm", "llms", "large language models"], &["nlp", "natural language processing"], &["computer vision"], &["langchain"], &["llama.cpp"], &["rag", "retrieval augmented generation"],
    &["solana"], &["ethereum"], &["web3"], &["smart contracts"], &["blockchain"], &["anchor"],
    &["android"], &["ios"], &["react native"], &["flutter"], &["swiftui"], &["jetpack compose"],
    &["distributed systems"], &["microservices"], &["system design"], &["data structures", "algorithms"], &["testing", "unit testing", "tdd"], &["playwright"], &["selenium"], &["jest"], &["cypress"], &["agile", "scrum"], &["figma"], &["accessibility", "a11y"], &["security", "appsec"], &["cryptography"], &["networking", "tcp/ip"], &["wasm", "webassembly"], &["crdt", "yjs"],
];

static ALIAS_TO_CANON: Lazy<HashMap<&'static str, &'static str>> = Lazy::new(|| {
    let mut m = HashMap::new();
    for group in VOCAB {
        for a in *group {
            m.insert(*a, group[0]);
        }
    }
    m
});

static MATCHERS: Lazy<Vec<(&'static str, Regex)>> = Lazy::new(|| {
    let mut v = vec![];
    for group in VOCAB {
        let alts: Vec<String> = group.iter().map(|a| regex::escape(a)).collect();
        // Boundaries: not preceded/followed by an identifier char (handles c++, c#, .net, node.js).
        let pat = format!(r"(?i)(?:^|[^A-Za-z0-9_+#.])(?:{})(?:$|[^A-Za-z0-9_+#]|\.(?:\s|$))", alts.join("|"));
        v.push((group[0], Regex::new(&pat).unwrap()));
    }
    v
});

/// Canonical skill name for a user-entered skill (falls back to lowercase text).
pub fn canonicalize(s: &str) -> String {
    let l = s.trim().to_lowercase();
    ALIAS_TO_CANON.get(l.as_str()).map(|c| c.to_string()).unwrap_or(l)
}

/// Extract known skills mentioned in free text.
pub fn extract(text: &str) -> BTreeSet<String> {
    let padded = format!(" {text} ");
    let mut out = BTreeSet::new();
    for (canon, re) in MATCHERS.iter() {
        // Single-letter languages are too ambiguous in prose; require explicit "C programming"/"R language" style.
        if (*canon == "c" || *canon == "r") && !Regex::new(&format!(r"(?i)\b{} (programming|language)\b", canon)).unwrap().is_match(&padded) {
            continue;
        }
        if *canon == "go" && !Regex::new(r"(?i)(\bgolang\b|\bgo\b[,/ ]+(?:and |or |&)?(?:rust|python|java|c\+\+|kubernetes|docker|microservices|backend|services)|\b(?:in|with|using|experience in|proficiency in|written in) go\b|\bgo (?:developer|engineer|programming|services|backend))").unwrap().is_match(&padded) {
            continue;
        }
        if re.is_match(&padded) {
            out.insert(canon.to_string());
        }
    }
    out
}
