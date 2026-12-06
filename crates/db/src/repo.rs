//! Repositories. All queries use bind parameters (no string interpolation of user data).

use crate::db_err;
use chrono::{DateTime, Utc};
use olaf_core::job::NormalizedJob;
use olaf_core::profile::Profile;
use olaf_core::status::{ApplicationStatus, ApprovalKind, ApprovalStatus};
use olaf_core::{Error, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{postgres::PgRow, PgPool, QueryBuilder, Row};
use uuid::Uuid;

// ---------------------------------------------------------------- settings / kv

pub async fn get_setting<T: serde::de::DeserializeOwned>(pool: &PgPool, key: &str) -> Result<Option<T>> {
    let v: Option<Value> = sqlx::query_scalar("SELECT value FROM settings WHERE key = $1").bind(key).fetch_optional(pool).await.map_err(db_err)?;
    match v {
        Some(v) => Ok(Some(serde_json::from_value(v)?)),
        None => Ok(None),
    }
}

pub async fn set_setting<T: Serialize>(pool: &PgPool, key: &str, value: &T) -> Result<()> {
    sqlx::query("INSERT INTO settings (key, value) VALUES ($1, $2) ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = now()")
        .bind(key)
        .bind(serde_json::to_value(value)?)
        .execute(pool)
        .await
        .map_err(db_err)?;
    Ok(())
}

// ---------------------------------------------------------------- profile

pub async fn get_profile(pool: &PgPool) -> Result<Option<(Profile, i32)>> {
    let row = sqlx::query("SELECT data, version FROM profile WHERE id = 1").fetch_optional(pool).await.map_err(db_err)?;
    match row {
        Some(r) => {
            let data: Value = r.get("data");
            Ok(Some((serde_json::from_value(data)?, r.get("version"))))
        }
        None => Ok(None),
    }
}

/// Saves the canonical profile (ids are assigned if missing) and bumps the version.
pub async fn save_profile(pool: &PgPool, profile: &Profile) -> Result<i32> {
    let mut p = profile.clone();
    p.ensure_ids();
    let v: i32 = sqlx::query_scalar(
        "INSERT INTO profile (id, data) VALUES (1, $1)
         ON CONFLICT (id) DO UPDATE SET data = EXCLUDED.data, version = profile.version + 1, updated_at = now()
         RETURNING version",
    )
    .bind(serde_json::to_value(&p)?)
    .fetch_one(pool)
    .await
    .map_err(db_err)?;
    Ok(v)
}

// ---------------------------------------------------------------- documents

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct DocumentRow {
    pub id: Uuid,
    pub kind: String,
    pub filename: String,
    pub mime: String,
    pub sha256: String,
    pub stored_path: String,
    pub extracted_text: Option<String>,
    pub created_at: DateTime<Utc>,
}

pub async fn insert_document(pool: &PgPool, kind: &str, filename: &str, mime: &str, sha256: &str, stored_path: &str, text: Option<&str>) -> Result<DocumentRow> {
    // Re-uploading identical content returns the existing row (avoids redundant parsing).
    if let Some(r) = sqlx::query_as::<_, DocumentRow>("SELECT * FROM documents WHERE kind = $1 AND sha256 = $2").bind(kind).bind(sha256).fetch_optional(pool).await.map_err(db_err)? {
        return Ok(r);
    }
    sqlx::query_as::<_, DocumentRow>(
        "INSERT INTO documents (kind, filename, mime, sha256, stored_path, extracted_text) VALUES ($1,$2,$3,$4,$5,$6) RETURNING *",
    )
    .bind(kind).bind(filename).bind(mime).bind(sha256).bind(stored_path).bind(text)
    .fetch_one(pool).await.map_err(db_err)
}

pub async fn list_documents(pool: &PgPool, kind: Option<&str>) -> Result<Vec<DocumentRow>> {
    sqlx::query_as::<_, DocumentRow>("SELECT * FROM documents WHERE ($1::text IS NULL OR kind = $1) ORDER BY created_at DESC")
        .bind(kind).fetch_all(pool).await.map_err(db_err)
}

pub async fn delete_document(pool: &PgPool, id: Uuid) -> Result<Option<String>> {
    sqlx::query_scalar("DELETE FROM documents WHERE id = $1 RETURNING stored_path").bind(id).fetch_optional(pool).await.map_err(db_err)
}

// ---------------------------------------------------------------- companies

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct CompanyRow {
    pub id: Uuid,
    pub name: String,
    pub ats: String,
    pub board_token: String,
    pub careers_url: Option<String>,
    pub curated: bool,
    pub enabled: bool,
    pub last_fetched_at: Option<DateTime<Utc>>,
    pub last_error: Option<String>,
}

pub async fn upsert_company(pool: &PgPool, name: &str, ats: &str, board_token: &str, careers_url: Option<&str>, curated: bool) -> Result<CompanyRow> {
    sqlx::query_as::<_, CompanyRow>(
        "INSERT INTO companies (name, ats, board_token, careers_url, curated) VALUES ($1,$2,$3,$4,$5)
         ON CONFLICT (ats, board_token) DO UPDATE SET name = EXCLUDED.name,
             careers_url = COALESCE(EXCLUDED.careers_url, companies.careers_url)
         RETURNING id, name, ats, board_token, careers_url, curated, enabled, last_fetched_at, last_error",
    )
    .bind(name).bind(ats).bind(board_token).bind(careers_url).bind(curated)
    .fetch_one(pool).await.map_err(db_err)
}

pub async fn list_companies(pool: &PgPool, only_enabled: bool) -> Result<Vec<CompanyRow>> {
    sqlx::query_as::<_, CompanyRow>(
        "SELECT id, name, ats, board_token, careers_url, curated, enabled, last_fetched_at, last_error FROM companies
         WHERE (NOT $1 OR enabled) ORDER BY name",
    )
    .bind(only_enabled).fetch_all(pool).await.map_err(db_err)
}

pub async fn set_company_enabled(pool: &PgPool, id: Uuid, enabled: bool) -> Result<()> {
    sqlx::query("UPDATE companies SET enabled = $2 WHERE id = $1").bind(id).bind(enabled).execute(pool).await.map_err(db_err)?;
    Ok(())
}

pub async fn delete_company(pool: &PgPool, id: Uuid) -> Result<()> {
    sqlx::query("DELETE FROM companies WHERE id = $1 AND NOT curated").bind(id).execute(pool).await.map_err(db_err)?;
    Ok(())
}

pub async fn record_company_fetch(pool: &PgPool, id: Uuid, error: Option<&str>) -> Result<()> {
    sqlx::query("UPDATE companies SET last_fetched_at = now(), last_error = $2 WHERE id = $1").bind(id).bind(error).execute(pool).await.map_err(db_err)?;
    Ok(())
}

// ---------------------------------------------------------------- jobs

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpsertOutcome {
    pub id: Uuid,
    pub is_new: bool,
    pub duplicate_of: Option<Uuid>,
}

/// Insert or refresh a job. `discovered_at` is set only on first insert; `published_at` only from source data.
pub async fn upsert_job(pool: &PgPool, company_id: Option<Uuid>, j: &NormalizedJob) -> Result<UpsertOutcome> {
    let dedup = j.dedup_key();
    let row = sqlx::query(
        "INSERT INTO jobs (source, source_job_id, company_id, company_name, board_token, title, location, remote_type, employment_type,
             department, description_text, description_html, job_url, apply_url, published_at, source_updated_at, dedup_key, raw)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18)
         ON CONFLICT (source, board_token, source_job_id) DO UPDATE SET
             company_id = COALESCE(EXCLUDED.company_id, jobs.company_id),
             title = EXCLUDED.title, location = EXCLUDED.location, remote_type = EXCLUDED.remote_type,
             employment_type = EXCLUDED.employment_type, department = EXCLUDED.department,
             description_text = EXCLUDED.description_text, description_html = EXCLUDED.description_html,
             job_url = EXCLUDED.job_url, apply_url = EXCLUDED.apply_url,
             published_at = COALESCE(EXCLUDED.published_at, jobs.published_at),
             source_updated_at = EXCLUDED.source_updated_at, dedup_key = EXCLUDED.dedup_key, raw = EXCLUDED.raw,
             last_seen_at = now(), closed_at = NULL
         RETURNING id, (xmax = 0) AS is_new",
    )
    .bind(j.source.as_str()).bind(&j.source_job_id).bind(company_id).bind(&j.company_name).bind(&j.board_token)
    .bind(&j.title).bind(&j.location).bind(j.remote_type.as_str()).bind(j.employment_type.as_str())
    .bind(&j.department).bind(&j.description_text).bind(&j.description_html).bind(&j.job_url).bind(&j.apply_url)
    .bind(j.published_at).bind(j.updated_at).bind(&dedup).bind(&j.raw)
    .fetch_one(pool).await.map_err(db_err)?;
    let id: Uuid = row.get("id");
    let is_new: bool = row.get("is_new");
    let mut duplicate_of = None;
    if is_new {
        // Cross-source duplicate: same normalized company/title/location on a different board.
        duplicate_of = sqlx::query_scalar::<_, Option<Uuid>>(
            "UPDATE jobs SET duplicate_of = (
                 SELECT j2.id FROM jobs j2
                 WHERE j2.dedup_key = jobs.dedup_key AND j2.id <> jobs.id AND j2.duplicate_of IS NULL
                   AND (j2.source <> jobs.source OR j2.board_token <> jobs.board_token)
                 ORDER BY j2.discovered_at LIMIT 1)
             WHERE id = $1 RETURNING duplicate_of",
        )
        .bind(id).fetch_optional(pool).await.map_err(db_err)?.flatten();
    }
    Ok(UpsertOutcome { id, is_new, duplicate_of })
}

/// After a *complete* successful fetch of a board, mark jobs no longer listed as closed.
pub async fn close_missing_jobs(pool: &PgPool, source: &str, board_token: &str, seen_ids: &[String]) -> Result<u64> {
    let r = sqlx::query("UPDATE jobs SET closed_at = now() WHERE source = $1 AND board_token = $2 AND closed_at IS NULL AND NOT (source_job_id = ANY($3))")
        .bind(source).bind(board_token).bind(seen_ids).execute(pool).await.map_err(db_err)?;
    Ok(r.rows_affected())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobRow {
    pub id: Uuid,
    pub source: String,
    pub source_job_id: String,
    pub company_name: String,
    pub title: String,
    pub location: Option<String>,
    pub remote_type: String,
    pub employment_type: String,
    pub department: Option<String>,
    pub description_text: String,
    pub job_url: String,
    pub apply_url: String,
    pub published_at: Option<DateTime<Utc>>,
    pub discovered_at: DateTime<Utc>,
    pub closed_at: Option<DateTime<Utc>>,
    pub duplicate_of: Option<Uuid>,
    pub score: Option<f64>,
    pub breakdown: Option<Value>,
    pub application_status: Option<String>,
}

fn job_row(r: &PgRow) -> JobRow {
    JobRow {
        id: r.get("id"), source: r.get("source"), source_job_id: r.get("source_job_id"), company_name: r.get("company_name"),
        title: r.get("title"), location: r.get("location"), remote_type: r.get("remote_type"), employment_type: r.get("employment_type"),
        department: r.get("department"), description_text: r.get("description_text"), job_url: r.get("job_url"), apply_url: r.get("apply_url"),
        published_at: r.get("published_at"), discovered_at: r.get("discovered_at"), closed_at: r.get("closed_at"),
        duplicate_of: r.get("duplicate_of"), score: r.get("score"), breakdown: r.get("breakdown"),
        application_status: r.get("application_status"),
    }
}

const JOB_SELECT: &str = "SELECT j.id, j.source, j.source_job_id, j.company_name, j.title, j.location, j.remote_type, j.employment_type, j.department,
    j.description_text, j.job_url, j.apply_url, j.published_at, j.discovered_at, j.closed_at, j.duplicate_of,
    s.score, s.breakdown, a.status AS application_status
    FROM jobs j LEFT JOIN job_scores s ON s.job_id = j.id LEFT JOIN applications a ON a.job_id = j.id";

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct JobQuery {
    pub search: Option<String>,
    pub min_score: Option<f64>,
    pub source: Option<String>,
    pub remote_type: Option<String>,
    pub discovered_since: Option<DateTime<Utc>>,
    pub include_closed: bool,
    pub include_duplicates: bool,
    pub exclude_applied: bool,
    /// "score" (default) | "recent" | "published"
    pub order: Option<String>,
    pub limit: i64,
    pub offset: i64,
}

pub async fn query_jobs(pool: &PgPool, q: &JobQuery) -> Result<(Vec<JobRow>, i64)> {
    fn filters<'a>(b: &mut QueryBuilder<'a, sqlx::Postgres>, q: &'a JobQuery) {
        b.push(" WHERE TRUE");
        if !q.include_closed { b.push(" AND j.closed_at IS NULL"); }
        if !q.include_duplicates { b.push(" AND j.duplicate_of IS NULL"); }
        if q.exclude_applied { b.push(" AND (a.status IS NULL OR a.status NOT IN ('applied','interview','rejected','offer','archived'))"); }
        if let Some(s) = &q.search {
            let like = format!("%{}%", s.replace('%', "\\%").replace('_', "\\_"));
            b.push(" AND (j.title ILIKE ").push_bind(like.clone()).push(" OR j.company_name ILIKE ").push_bind(like.clone()).push(" OR j.location ILIKE ").push_bind(like).push(")");
        }
        if let Some(m) = q.min_score { b.push(" AND s.score >= ").push_bind(m); }
        if let Some(s) = &q.source { b.push(" AND j.source = ").push_bind(s.as_str()); }
        if let Some(r) = &q.remote_type { b.push(" AND j.remote_type = ").push_bind(r.as_str()); }
        if let Some(d) = q.discovered_since { b.push(" AND j.discovered_at >= ").push_bind(d); }
    }
    let mut cb = QueryBuilder::new("SELECT count(*) FROM jobs j LEFT JOIN job_scores s ON s.job_id = j.id LEFT JOIN applications a ON a.job_id = j.id");
    filters(&mut cb, q);
    let total: i64 = cb.build_query_scalar().fetch_one(pool).await.map_err(db_err)?;

    let mut b = QueryBuilder::new(JOB_SELECT);
    filters(&mut b, q);
    b.push(match q.order.as_deref() {
        Some("recent") => " ORDER BY j.discovered_at DESC",
        Some("published") => " ORDER BY j.published_at DESC NULLS LAST",
        _ => " ORDER BY s.score DESC NULLS LAST, j.discovered_at DESC",
    });
    b.push(" LIMIT ").push_bind(q.limit.clamp(1, 200)).push(" OFFSET ").push_bind(q.offset.max(0));
    let rows = b.build().fetch_all(pool).await.map_err(db_err)?;
    Ok((rows.iter().map(job_row).collect(), total))
}

pub async fn get_job(pool: &PgPool, id: Uuid) -> Result<JobRow> {
    let mut b = QueryBuilder::new(JOB_SELECT);
    b.push(" WHERE j.id = ").push_bind(id);
    let r = b.build().fetch_optional(pool).await.map_err(db_err)?;
    r.as_ref().map(job_row).ok_or_else(|| Error::NotFound(format!("job {id}")))
}

pub async fn upsert_score(pool: &PgPool, job_id: Uuid, score: f64, breakdown: &Value) -> Result<()> {
    sqlx::query("INSERT INTO job_scores (job_id, score, breakdown) VALUES ($1,$2,$3) ON CONFLICT (job_id) DO UPDATE SET score = EXCLUDED.score, breakdown = EXCLUDED.breakdown, computed_at = now()")
        .bind(job_id).bind(score).bind(breakdown).execute(pool).await.map_err(db_err)?;
    Ok(())
}

/// Jobs without a score yet (or all, when `rescore`), in pages, for the ranking pass.
pub async fn jobs_for_scoring(pool: &PgPool, rescore: bool, limit: i64) -> Result<Vec<JobRow>> {
    let mut b = QueryBuilder::new(JOB_SELECT);
    b.push(" WHERE j.closed_at IS NULL AND j.duplicate_of IS NULL");
    if !rescore { b.push(" AND s.job_id IS NULL"); }
    b.push(" ORDER BY j.discovered_at DESC LIMIT ").push_bind(limit);
    let rows = b.build().fetch_all(pool).await.map_err(db_err)?;
    Ok(rows.iter().map(job_row).collect())
}

// ---------------------------------------------------------------- applications

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct ApplicationRow {
    pub id: Uuid,
    pub job_id: Uuid,
    pub dedup_key: String,
    pub status: String,
    pub match_score: Option<f64>,
    pub original_resume_id: Option<Uuid>,
    pub tailored_resume_id: Option<Uuid>,
    pub cold_email_id: Option<Uuid>,
    pub form_state: String,
    pub applied_at: Option<DateTime<Utc>>,
    pub follow_up_at: Option<DateTime<Utc>>,
    pub notes: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// Create the tracker row for a job (idempotent: one application per job).
pub async fn ensure_application(pool: &PgPool, job_id: Uuid, status: ApplicationStatus, score: Option<f64>) -> Result<ApplicationRow> {
    sqlx::query_as::<_, ApplicationRow>(
        "INSERT INTO applications (job_id, dedup_key, status, match_score)
         SELECT id, dedup_key, $2, $3 FROM jobs WHERE id = $1
         ON CONFLICT (job_id) DO UPDATE SET match_score = COALESCE(EXCLUDED.match_score, applications.match_score), updated_at = now()
         RETURNING *",
    )
    .bind(job_id).bind(status.as_str()).bind(score)
    .fetch_one(pool).await.map_err(db_err)
}

/// Status change. Moving to a submitted status requires a prior executed approval — enforced here
/// so no code path can mark "applied" without one.
pub async fn set_application_status(pool: &PgPool, id: Uuid, status: ApplicationStatus) -> Result<ApplicationRow> {
    if status == ApplicationStatus::Applied {
        let ok: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM approvals WHERE application_id = $1 AND kind = 'submit_application' AND status = 'executed')")
            .bind(id).fetch_one(pool).await.map_err(db_err)?;
        if !ok {
            return Err(Error::ApprovalRequired("an executed submit approval is required before marking an application as applied".into()));
        }
    }
    sqlx::query_as::<_, ApplicationRow>(
        "UPDATE applications SET status = $2, applied_at = CASE WHEN $2 = 'applied' AND applied_at IS NULL THEN now() ELSE applied_at END, updated_at = now() WHERE id = $1 RETURNING *",
    )
    .bind(id).bind(status.as_str()).fetch_one(pool).await.map_err(db_err)
}

/// Manual status override for statuses that follow submission (interview/rejected/offer/archived)
/// or pre-submission planning. `Applied` must go through `set_application_status`.
pub async fn set_application_fields(pool: &PgPool, id: Uuid, notes: Option<&str>, follow_up_at: Option<Option<DateTime<Utc>>>, tailored: Option<Uuid>, email: Option<Uuid>, form_state: Option<&str>) -> Result<ApplicationRow> {
    let mut b = QueryBuilder::new("UPDATE applications SET updated_at = now()");
    if let Some(n) = notes { b.push(", notes = ").push_bind(n); }
    if let Some(f) = follow_up_at { b.push(", follow_up_at = ").push_bind(f); }
    if let Some(t) = tailored { b.push(", tailored_resume_id = ").push_bind(t); }
    if let Some(e) = email { b.push(", cold_email_id = ").push_bind(e); }
    if let Some(s) = form_state { b.push(", form_state = ").push_bind(s); }
    b.push(" WHERE id = ").push_bind(id).push(" RETURNING *");
    b.build_query_as::<ApplicationRow>().fetch_one(pool).await.map_err(db_err)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApplicationListItem {
    pub application: ApplicationRow,
    pub company_name: String,
    pub title: String,
    pub job_url: String,
    pub source: String,
    pub discovered_at: DateTime<Utc>,
    pub published_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ApplicationQuery {
    pub status: Option<String>,
    pub search: Option<String>,
    pub limit: i64,
    pub offset: i64,
}

pub async fn list_applications(pool: &PgPool, q: &ApplicationQuery) -> Result<(Vec<ApplicationListItem>, i64)> {
    let mut b = QueryBuilder::new(
        "SELECT a.*, j.company_name, j.title, j.job_url, j.source, j.discovered_at, j.published_at, count(*) OVER() AS total
         FROM applications a JOIN jobs j ON j.id = a.job_id WHERE TRUE",
    );
    if let Some(s) = &q.status { b.push(" AND a.status = ").push_bind(s.as_str()); }
    if let Some(s) = &q.search {
        let like = format!("%{}%", s.replace('%', "\\%").replace('_', "\\_"));
        b.push(" AND (j.title ILIKE ").push_bind(like.clone()).push(" OR j.company_name ILIKE ").push_bind(like).push(")");
    }
    b.push(" ORDER BY a.updated_at DESC LIMIT ").push_bind(q.limit.clamp(1, 200)).push(" OFFSET ").push_bind(q.offset.max(0));
    let rows = b.build().fetch_all(pool).await.map_err(db_err)?;
    let total = rows.first().map(|r| r.get::<i64, _>("total")).unwrap_or(0);
    let items = rows.iter().map(|r| {
        use sqlx::FromRow;
        Ok(ApplicationListItem {
            application: ApplicationRow::from_row(r).map_err(db_err)?,
            company_name: r.get("company_name"), title: r.get("title"), job_url: r.get("job_url"),
            source: r.get("source"), discovered_at: r.get("discovered_at"), published_at: r.get("published_at"),
        })
    }).collect::<Result<Vec<_>>>()?;
    Ok((items, total))
}

pub async fn get_application(pool: &PgPool, id: Uuid) -> Result<ApplicationRow> {
    sqlx::query_as::<_, ApplicationRow>("SELECT * FROM applications WHERE id = $1").bind(id).fetch_optional(pool).await.map_err(db_err)?.ok_or_else(|| Error::NotFound(format!("application {id}")))
}

pub async fn application_for_job(pool: &PgPool, job_id: Uuid) -> Result<Option<ApplicationRow>> {
    sqlx::query_as::<_, ApplicationRow>("SELECT * FROM applications WHERE job_id = $1").bind(job_id).fetch_optional(pool).await.map_err(db_err)
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Stats {
    pub total_jobs: i64,
    pub new_last_7d: i64,
    pub high_match: i64,
    pub by_status: Vec<(String, i64)>,
    pub pending_approvals: i64,
    pub follow_ups_due: i64,
    pub companies: i64,
}

pub async fn stats(pool: &PgPool, high_match_threshold: f64) -> Result<Stats> {
    let total_jobs: i64 = sqlx::query_scalar("SELECT count(*) FROM jobs WHERE closed_at IS NULL AND duplicate_of IS NULL").fetch_one(pool).await.map_err(db_err)?;
    let new_last_7d: i64 = sqlx::query_scalar("SELECT count(*) FROM jobs WHERE discovered_at > now() - interval '7 days' AND duplicate_of IS NULL").fetch_one(pool).await.map_err(db_err)?;
    let high_match: i64 = sqlx::query_scalar("SELECT count(*) FROM job_scores s JOIN jobs j ON j.id = s.job_id WHERE s.score >= $1 AND j.closed_at IS NULL AND j.duplicate_of IS NULL").bind(high_match_threshold).fetch_one(pool).await.map_err(db_err)?;
    let by_status = sqlx::query("SELECT status, count(*) AS n FROM applications GROUP BY status ORDER BY status").fetch_all(pool).await.map_err(db_err)?
        .iter().map(|r| (r.get::<String, _>("status"), r.get::<i64, _>("n"))).collect();
    let pending_approvals: i64 = sqlx::query_scalar("SELECT count(*) FROM approvals WHERE status = 'pending'").fetch_one(pool).await.map_err(db_err)?;
    let follow_ups_due: i64 = sqlx::query_scalar("SELECT count(*) FROM applications WHERE follow_up_at IS NOT NULL AND follow_up_at <= now() AND status IN ('applied','interview')").fetch_one(pool).await.map_err(db_err)?;
    let companies: i64 = sqlx::query_scalar("SELECT count(*) FROM companies WHERE enabled").fetch_one(pool).await.map_err(db_err)?;
    Ok(Stats { total_jobs, new_last_7d, high_match, by_status, pending_approvals, follow_ups_due, companies })
}

// ---------------------------------------------------------------- approvals

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct ApprovalRow {
    pub id: Uuid,
    pub kind: String,
    pub application_id: Option<Uuid>,
    pub job_id: Option<Uuid>,
    pub title: String,
    pub payload: Value,
    pub status: String,
    pub idempotency_key: String,
    pub result: Option<Value>,
    pub created_at: DateTime<Utc>,
    pub decided_at: Option<DateTime<Utc>>,
    pub executed_at: Option<DateTime<Utc>>,
}

/// Creates a pending approval. Returns the existing one if the same idempotency key was already queued
/// (e.g. the workflow re-ran) so the user never sees duplicates.
pub async fn create_approval(pool: &PgPool, kind: ApprovalKind, application_id: Option<Uuid>, job_id: Option<Uuid>, title: &str, payload: &Value, idempotency_key: &str) -> Result<ApprovalRow> {
    sqlx::query_as::<_, ApprovalRow>(
        "INSERT INTO approvals (kind, application_id, job_id, title, payload, idempotency_key) VALUES ($1,$2,$3,$4,$5,$6)
         ON CONFLICT (idempotency_key) DO UPDATE SET idempotency_key = approvals.idempotency_key RETURNING *",
    )
    .bind(kind.as_str()).bind(application_id).bind(job_id).bind(title).bind(payload).bind(idempotency_key)
    .fetch_one(pool).await.map_err(db_err)
}

pub async fn get_approval(pool: &PgPool, id: Uuid) -> Result<ApprovalRow> {
    sqlx::query_as::<_, ApprovalRow>("SELECT * FROM approvals WHERE id = $1").bind(id).fetch_optional(pool).await.map_err(db_err)?.ok_or_else(|| Error::NotFound(format!("approval {id}")))
}

pub async fn list_approvals(pool: &PgPool, status: Option<ApprovalStatus>, limit: i64) -> Result<Vec<ApprovalRow>> {
    sqlx::query_as::<_, ApprovalRow>("SELECT * FROM approvals WHERE ($1::text IS NULL OR status = $1) ORDER BY created_at DESC LIMIT $2")
        .bind(status.map(|s| s.as_str())).bind(limit.clamp(1, 500)).fetch_all(pool).await.map_err(db_err)
}

/// Edit payload of a *pending* approval (user edits the email/answers before approving).
pub async fn update_approval_payload(pool: &PgPool, id: Uuid, payload: &Value) -> Result<ApprovalRow> {
    sqlx::query_as::<_, ApprovalRow>("UPDATE approvals SET payload = $2 WHERE id = $1 AND status = 'pending' RETURNING *")
        .bind(id).bind(payload).fetch_optional(pool).await.map_err(db_err)?
        .ok_or_else(|| Error::Conflict("approval is not pending".into()))
}

/// pending -> approved | rejected. Atomic: only a pending approval can be decided, exactly once.
pub async fn decide_approval(pool: &PgPool, id: Uuid, approve: bool) -> Result<ApprovalRow> {
    let to = if approve { ApprovalStatus::Approved } else { ApprovalStatus::Rejected };
    sqlx::query_as::<_, ApprovalRow>("UPDATE approvals SET status = $2, decided_at = now() WHERE id = $1 AND status = 'pending' RETURNING *")
        .bind(id).bind(to.as_str()).fetch_optional(pool).await.map_err(db_err)?
        .ok_or_else(|| Error::Conflict("approval is not pending (already decided?)".into()))
}

/// approved -> executed | failed. Only an *approved* approval may be executed: this is the gate
/// every external action passes through.
pub async fn finish_approval(pool: &PgPool, id: Uuid, ok: bool, result: &Value) -> Result<ApprovalRow> {
    let to = if ok { ApprovalStatus::Executed } else { ApprovalStatus::Failed };
    sqlx::query_as::<_, ApprovalRow>("UPDATE approvals SET status = $2, result = $3, executed_at = now() WHERE id = $1 AND status = 'approved' RETURNING *")
        .bind(id).bind(to.as_str()).bind(result).fetch_optional(pool).await.map_err(db_err)?
        .ok_or_else(|| Error::ApprovalRequired("approval must be in 'approved' state".into()))
}

pub async fn cancel_approval(pool: &PgPool, id: Uuid) -> Result<()> {
    sqlx::query("UPDATE approvals SET status = 'cancelled', decided_at = now() WHERE id = $1 AND status IN ('pending','approved')").bind(id).execute(pool).await.map_err(db_err)?;
    Ok(())
}

// ---------------------------------------------------------------- resume versions

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct ResumeVersionRow {
    pub id: Uuid,
    pub job_id: Option<Uuid>,
    pub parent_id: Option<Uuid>,
    pub kind: String,
    pub content: Value,
    pub grounding: Option<Value>,
    pub model: Option<String>,
    pub edited_by_user: bool,
    pub created_at: DateTime<Utc>,
}

pub async fn insert_resume_version(pool: &PgPool, job_id: Option<Uuid>, parent_id: Option<Uuid>, kind: &str, content: &Value, grounding: Option<&Value>, model: Option<&str>, edited: bool) -> Result<ResumeVersionRow> {
    sqlx::query_as::<_, ResumeVersionRow>(
        "INSERT INTO resume_versions (job_id, parent_id, kind, content, grounding, model, edited_by_user) VALUES ($1,$2,$3,$4,$5,$6,$7) RETURNING *",
    )
    .bind(job_id).bind(parent_id).bind(kind).bind(content).bind(grounding).bind(model).bind(edited)
    .fetch_one(pool).await.map_err(db_err)
}

pub async fn list_resume_versions(pool: &PgPool, job_id: Uuid) -> Result<Vec<ResumeVersionRow>> {
    sqlx::query_as::<_, ResumeVersionRow>("SELECT * FROM resume_versions WHERE job_id = $1 ORDER BY created_at DESC").bind(job_id).fetch_all(pool).await.map_err(db_err)
}

pub async fn get_resume_version(pool: &PgPool, id: Uuid) -> Result<ResumeVersionRow> {
    sqlx::query_as::<_, ResumeVersionRow>("SELECT * FROM resume_versions WHERE id = $1").bind(id).fetch_optional(pool).await.map_err(db_err)?.ok_or_else(|| Error::NotFound(format!("resume version {id}")))
}

// ---------------------------------------------------------------- emails

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct EmailRow {
    pub id: Uuid,
    pub job_id: Option<Uuid>,
    pub kind: String,
    pub to_addr: Option<String>,
    pub subject: String,
    pub body: String,
    pub attach_resume_id: Option<Uuid>,
    pub status: String,
    pub gmail_message_id: Option<String>,
    pub gmail_thread_id: Option<String>,
    pub sent_at: Option<DateTime<Utc>>,
    pub error: Option<String>,
    pub model: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

pub async fn insert_email(pool: &PgPool, job_id: Option<Uuid>, kind: &str, to_addr: Option<&str>, subject: &str, body: &str, attach: Option<Uuid>, model: Option<&str>) -> Result<EmailRow> {
    sqlx::query_as::<_, EmailRow>("INSERT INTO emails (job_id, kind, to_addr, subject, body, attach_resume_id, model) VALUES ($1,$2,$3,$4,$5,$6,$7) RETURNING *")
        .bind(job_id).bind(kind).bind(to_addr).bind(subject).bind(body).bind(attach).bind(model).fetch_one(pool).await.map_err(db_err)
}

pub async fn update_email_draft(pool: &PgPool, id: Uuid, to_addr: Option<&str>, subject: &str, body: &str) -> Result<EmailRow> {
    sqlx::query_as::<_, EmailRow>("UPDATE emails SET to_addr = $2, subject = $3, body = $4, updated_at = now() WHERE id = $1 AND status IN ('draft','pending_approval') RETURNING *")
        .bind(id).bind(to_addr).bind(subject).bind(body).fetch_optional(pool).await.map_err(db_err)?.ok_or_else(|| Error::Conflict("email can no longer be edited".into()))
}

pub async fn set_email_status(pool: &PgPool, id: Uuid, status: &str, gmail_message_id: Option<&str>, gmail_thread_id: Option<&str>, error: Option<&str>) -> Result<EmailRow> {
    sqlx::query_as::<_, EmailRow>(
        "UPDATE emails SET status = $2, gmail_message_id = COALESCE($3, gmail_message_id), gmail_thread_id = COALESCE($4, gmail_thread_id), error = $5,
             sent_at = CASE WHEN $2 = 'sent' THEN now() ELSE sent_at END, updated_at = now() WHERE id = $1 RETURNING *",
    )
    .bind(id).bind(status).bind(gmail_message_id).bind(gmail_thread_id).bind(error).fetch_one(pool).await.map_err(db_err)
}

pub async fn get_email(pool: &PgPool, id: Uuid) -> Result<EmailRow> {
    sqlx::query_as::<_, EmailRow>("SELECT * FROM emails WHERE id = $1").bind(id).fetch_optional(pool).await.map_err(db_err)?.ok_or_else(|| Error::NotFound(format!("email {id}")))
}

pub async fn list_emails(pool: &PgPool, job_id: Option<Uuid>, limit: i64) -> Result<Vec<EmailRow>> {
    sqlx::query_as::<_, EmailRow>("SELECT * FROM emails WHERE ($1::uuid IS NULL OR job_id = $1) ORDER BY created_at DESC LIMIT $2").bind(job_id).bind(limit.clamp(1, 500)).fetch_all(pool).await.map_err(db_err)
}

// ---------------------------------------------------------------- writing DNA

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct WritingSampleRow {
    pub id: Uuid,
    pub source: String,
    pub label: Option<String>,
    pub content: String,
    pub created_at: DateTime<Utc>,
}

pub async fn add_writing_sample(pool: &PgPool, source: &str, label: Option<&str>, content: &str) -> Result<WritingSampleRow> {
    sqlx::query_as::<_, WritingSampleRow>("INSERT INTO writing_samples (source, label, content) VALUES ($1,$2,$3) RETURNING *").bind(source).bind(label).bind(content).fetch_one(pool).await.map_err(db_err)
}
pub async fn list_writing_samples(pool: &PgPool) -> Result<Vec<WritingSampleRow>> {
    sqlx::query_as::<_, WritingSampleRow>("SELECT * FROM writing_samples ORDER BY created_at DESC").fetch_all(pool).await.map_err(db_err)
}
pub async fn delete_writing_sample(pool: &PgPool, id: Uuid) -> Result<()> {
    sqlx::query("DELETE FROM writing_samples WHERE id = $1").bind(id).execute(pool).await.map_err(db_err)?;
    Ok(())
}
pub async fn get_writing_profile(pool: &PgPool) -> Result<Option<(Value, bool)>> {
    let r = sqlx::query("SELECT data, edited FROM writing_profile WHERE id = 1").fetch_optional(pool).await.map_err(db_err)?;
    Ok(r.map(|r| (r.get("data"), r.get("edited"))))
}
pub async fn save_writing_profile(pool: &PgPool, data: &Value, edited: bool) -> Result<()> {
    sqlx::query("INSERT INTO writing_profile (id, data, edited) VALUES (1,$1,$2) ON CONFLICT (id) DO UPDATE SET data = EXCLUDED.data, edited = EXCLUDED.edited, updated_at = now()")
        .bind(data).bind(edited).execute(pool).await.map_err(db_err)?;
    Ok(())
}
pub async fn delete_writing_dna(pool: &PgPool) -> Result<()> {
    sqlx::query("DELETE FROM writing_profile").execute(pool).await.map_err(db_err)?;
    sqlx::query("DELETE FROM writing_samples").execute(pool).await.map_err(db_err)?;
    Ok(())
}

// ---------------------------------------------------------------- tasks, notifications, audit

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct TaskRow {
    pub id: Uuid,
    pub kind: String,
    pub status: String,
    pub progress: f32,
    pub message: Option<String>,
    pub started_at: DateTime<Utc>,
    pub finished_at: Option<DateTime<Utc>>,
}

pub async fn create_task(pool: &PgPool, kind: &str) -> Result<TaskRow> {
    sqlx::query_as::<_, TaskRow>("INSERT INTO tasks (kind) VALUES ($1) RETURNING *").bind(kind).fetch_one(pool).await.map_err(db_err)
}
pub async fn update_task(pool: &PgPool, id: Uuid, status: &str, progress: f32, message: Option<&str>) -> Result<()> {
    sqlx::query("UPDATE tasks SET status = $2, progress = $3, message = $4, finished_at = CASE WHEN $2 IN ('completed','failed','cancelled') THEN now() ELSE NULL END WHERE id = $1")
        .bind(id).bind(status).bind(progress).bind(message).execute(pool).await.map_err(db_err)?;
    Ok(())
}
pub async fn recent_tasks(pool: &PgPool, limit: i64) -> Result<Vec<TaskRow>> {
    sqlx::query_as::<_, TaskRow>("SELECT * FROM tasks ORDER BY started_at DESC LIMIT $1").bind(limit).fetch_all(pool).await.map_err(db_err)
}
/// Tasks left 'running' by a crash/quit are marked failed at startup.
pub async fn fail_orphan_tasks(pool: &PgPool) -> Result<u64> {
    let r = sqlx::query("UPDATE tasks SET status = 'failed', message = 'interrupted by app exit', finished_at = now() WHERE status IN ('running','paused')").execute(pool).await.map_err(db_err)?;
    Ok(r.rows_affected())
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct NotificationRow {
    pub id: Uuid,
    pub kind: String,
    pub title: String,
    pub body: String,
    pub route: String,
    pub read: bool,
    pub created_at: DateTime<Utc>,
}
pub async fn add_notification(pool: &PgPool, kind: &str, title: &str, body: &str, route: &str) -> Result<NotificationRow> {
    sqlx::query_as::<_, NotificationRow>("INSERT INTO notifications (kind, title, body, route) VALUES ($1,$2,$3,$4) RETURNING *").bind(kind).bind(title).bind(body).bind(route).fetch_one(pool).await.map_err(db_err)
}
pub async fn list_notifications(pool: &PgPool, limit: i64) -> Result<Vec<NotificationRow>> {
    sqlx::query_as::<_, NotificationRow>("SELECT * FROM notifications ORDER BY created_at DESC LIMIT $1").bind(limit).fetch_all(pool).await.map_err(db_err)
}
pub async fn mark_notifications_read(pool: &PgPool) -> Result<()> {
    sqlx::query("UPDATE notifications SET read = TRUE WHERE NOT read").execute(pool).await.map_err(db_err)?;
    Ok(())
}

/// Audit entries must never contain resume text, email bodies or secrets — only ids and event names.
pub async fn audit(pool: &PgPool, event: &str, detail: &Value) -> Result<()> {
    sqlx::query("INSERT INTO audit_log (event, detail) VALUES ($1,$2)").bind(event).bind(detail).execute(pool).await.map_err(db_err)?;
    Ok(())
}

// ---------------------------------------------------------------- export / delete

/// Full export of user-owned data as JSON (documents referenced by path, not inlined).
pub async fn export_all(pool: &PgPool) -> Result<Value> {
    async fn table(pool: &PgPool, sql: &str) -> Result<Value> {
        let v: Value = sqlx::query_scalar(sql).fetch_one(pool).await.map_err(db_err)?;
        Ok(v)
    }
    Ok(serde_json::json!({
        "exported_at": Utc::now(),
        "settings": table(pool, "SELECT coalesce(jsonb_agg(to_jsonb(t)), '[]') FROM settings t").await?,
        "profile": table(pool, "SELECT coalesce(jsonb_agg(to_jsonb(t)), '[]') FROM profile t").await?,
        "documents": table(pool, "SELECT coalesce(jsonb_agg(to_jsonb(t) - 'extracted_text'), '[]') FROM documents t").await?,
        "companies": table(pool, "SELECT coalesce(jsonb_agg(to_jsonb(t)), '[]') FROM companies t").await?,
        "jobs": table(pool, "SELECT coalesce(jsonb_agg(to_jsonb(t) - 'raw'), '[]') FROM jobs t").await?,
        "job_scores": table(pool, "SELECT coalesce(jsonb_agg(to_jsonb(t)), '[]') FROM job_scores t").await?,
        "applications": table(pool, "SELECT coalesce(jsonb_agg(to_jsonb(t)), '[]') FROM applications t").await?,
        "resume_versions": table(pool, "SELECT coalesce(jsonb_agg(to_jsonb(t)), '[]') FROM resume_versions t").await?,
        "emails": table(pool, "SELECT coalesce(jsonb_agg(to_jsonb(t)), '[]') FROM emails t").await?,
        "approvals": table(pool, "SELECT coalesce(jsonb_agg(to_jsonb(t)), '[]') FROM approvals t").await?,
        "writing_samples": table(pool, "SELECT coalesce(jsonb_agg(to_jsonb(t)), '[]') FROM writing_samples t").await?,
        "writing_profile": table(pool, "SELECT coalesce(jsonb_agg(to_jsonb(t)), '[]') FROM writing_profile t").await?,
    }))
}

/// Deletes all personal data (profile, documents rows, resumes, emails, writing DNA, applications).
/// Curated company list and discovered public jobs are kept unless `include_jobs`.
pub async fn delete_all_user_data(pool: &PgPool, include_jobs: bool) -> Result<()> {
    let mut tx = pool.begin().await.map_err(db_err)?;
    for t in ["approvals", "emails", "applications", "resume_versions", "writing_samples", "writing_profile", "documents", "profile", "notifications", "tasks"] {
        sqlx::query(&format!("DELETE FROM {t}")).execute(&mut *tx).await.map_err(db_err)?; // table names are literals above
    }
    if include_jobs {
        sqlx::query("DELETE FROM job_scores").execute(&mut *tx).await.map_err(db_err)?;
        sqlx::query("DELETE FROM jobs").execute(&mut *tx).await.map_err(db_err)?;
    }
    sqlx::query("DELETE FROM settings WHERE key NOT IN ('curated_seeded')").execute(&mut *tx).await.map_err(db_err)?;
    sqlx::query("DELETE FROM audit_log").execute(&mut *tx).await.map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    Ok(())
}

// ---------------------------------------------------------------- engine helpers

/// The open (pending or approved-but-not-executed) approval of a kind for an application, if any.
pub async fn find_open_approval(pool: &PgPool, application_id: Uuid, kind: ApprovalKind) -> Result<Option<ApprovalRow>> {
    sqlx::query_as::<_, ApprovalRow>("SELECT * FROM approvals WHERE application_id = $1 AND kind = $2 AND status IN ('pending','approved') ORDER BY created_at DESC LIMIT 1")
        .bind(application_id).bind(kind.as_str()).fetch_optional(pool).await.map_err(db_err)
}

/// Open send-email approvals are keyed by email id inside the payload.
pub async fn find_open_email_approval(pool: &PgPool, email_id: Uuid) -> Result<Option<ApprovalRow>> {
    sqlx::query_as::<_, ApprovalRow>("SELECT * FROM approvals WHERE kind = 'send_email' AND status IN ('pending','approved') AND payload->>'email_id' = $1 ORDER BY created_at DESC LIMIT 1")
        .bind(email_id.to_string()).fetch_optional(pool).await.map_err(db_err)
}

/// Applications that were submitted `min_days` ago (or more), have no follow-up scheduled, and are not closed out.
pub async fn applications_needing_follow_up(pool: &PgPool, min_days: i64) -> Result<Vec<ApplicationRow>> {
    sqlx::query_as::<_, ApplicationRow>("SELECT * FROM applications WHERE status IN ('applied','interview') AND applied_at IS NOT NULL AND applied_at <= now() - make_interval(days => $1::int) AND (follow_up_at IS NULL OR follow_up_at <= now()) ORDER BY applied_at")
        .bind(min_days as i32).fetch_all(pool).await.map_err(db_err)
}

/// Unconditional status change for statuses that do not claim a submission (interview/rejected/offer/archived/...).
pub async fn set_status_unchecked(pool: &PgPool, id: Uuid, status: ApplicationStatus) -> Result<ApplicationRow> {
    if status == ApplicationStatus::Applied { return Err(Error::ApprovalRequired("use the approval flow or mark_applied".into())); }
    sqlx::query_as::<_, ApplicationRow>("UPDATE applications SET status = $2, updated_at = now() WHERE id = $1 RETURNING *").bind(id).bind(status.as_str()).fetch_one(pool).await.map_err(db_err)
}

pub async fn unread_notification_count(pool: &PgPool) -> Result<i64> {
    sqlx::query_scalar("SELECT count(*) FROM notifications WHERE NOT read").fetch_one(pool).await.map_err(db_err)
}

/// The USER states they applied outside olaf (no automation involved). Not an external action by olaf, so no approval needed.
pub async fn mark_applied_by_user(pool: &PgPool, id: Uuid) -> Result<ApplicationRow> {
    sqlx::query_as::<_, ApplicationRow>("UPDATE applications SET status = 'applied', applied_at = COALESCE(applied_at, now()), notes = CASE WHEN notes = '' THEN 'Marked as applied by you.' ELSE notes || E'\\nMarked as applied by you.' END, updated_at = now() WHERE id = $1 RETURNING *")
        .bind(id).fetch_one(pool).await.map_err(db_err)
}

pub async fn has_submitted_duplicate(pool: &PgPool, dedup_key: &str, except_application: Uuid) -> Result<bool> {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM applications WHERE dedup_key = $1 AND id <> $2 AND status IN ('applied','interview','rejected','offer'))").bind(dedup_key).bind(except_application).fetch_one(pool).await.map_err(db_err)
}

pub async fn set_original_resume(pool: &PgPool, application_id: Uuid, document_id: Uuid) -> Result<()> {
    sqlx::query("UPDATE applications SET original_resume_id = $2 WHERE id = $1").bind(application_id).bind(document_id).execute(pool).await.map_err(db_err)?;
    Ok(())
}

pub async fn database_size(pool: &PgPool) -> Result<i64> {
    sqlx::query_scalar("SELECT pg_database_size(current_database())").fetch_one(pool).await.map_err(db_err)
}
