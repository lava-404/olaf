-- JobPilot schema v1. All personal data stays in this local database.
CREATE EXTENSION IF NOT EXISTS pgcrypto;

CREATE TABLE app_meta (
    key   TEXT PRIMARY KEY,
    value JSONB NOT NULL
);

CREATE TABLE settings (
    key        TEXT PRIMARY KEY,
    value      JSONB NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- Canonical professional profile (single row). `data` is jobpilot_core::Profile.
CREATE TABLE profile (
    id         SMALLINT PRIMARY KEY DEFAULT 1 CHECK (id = 1),
    data       JSONB NOT NULL,
    version    INTEGER NOT NULL DEFAULT 1,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE documents (
    id             UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    kind           TEXT NOT NULL CHECK (kind IN ('original_resume','generated_resume','writing_sample','other')),
    filename       TEXT NOT NULL,
    mime           TEXT NOT NULL,
    sha256         TEXT NOT NULL,
    stored_path    TEXT NOT NULL,
    extracted_text TEXT,
    created_at     TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE UNIQUE INDEX documents_kind_sha ON documents (kind, sha256);

CREATE TABLE companies (
    id              UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    name            TEXT NOT NULL,
    ats             TEXT NOT NULL CHECK (ats IN ('greenhouse','lever','ashby','smartrecruiters')),
    board_token     TEXT NOT NULL,
    careers_url     TEXT,
    curated         BOOLEAN NOT NULL DEFAULT FALSE,
    enabled         BOOLEAN NOT NULL DEFAULT TRUE,
    last_fetched_at TIMESTAMPTZ,
    last_error      TEXT,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (ats, board_token)
);

CREATE TABLE jobs (
    id               UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    source           TEXT NOT NULL,
    source_job_id    TEXT NOT NULL,
    company_id       UUID REFERENCES companies(id) ON DELETE SET NULL,
    company_name     TEXT NOT NULL,
    board_token      TEXT NOT NULL,
    title            TEXT NOT NULL,
    location         TEXT,
    remote_type      TEXT NOT NULL DEFAULT 'unknown',
    employment_type  TEXT NOT NULL DEFAULT 'unknown',
    department       TEXT,
    description_text TEXT NOT NULL DEFAULT '',
    description_html TEXT,
    job_url          TEXT NOT NULL,
    apply_url        TEXT NOT NULL,
    published_at     TIMESTAMPTZ,            -- only when the source states it
    source_updated_at TIMESTAMPTZ,
    discovered_at    TIMESTAMPTZ NOT NULL DEFAULT now(),  -- when WE first saw it
    last_seen_at     TIMESTAMPTZ NOT NULL DEFAULT now(),
    closed_at        TIMESTAMPTZ,
    dedup_key        TEXT NOT NULL,
    duplicate_of     UUID REFERENCES jobs(id) ON DELETE SET NULL,
    raw              JSONB,
    UNIQUE (source, board_token, source_job_id)
);
CREATE INDEX jobs_dedup_key ON jobs (dedup_key);
CREATE INDEX jobs_discovered ON jobs (discovered_at DESC);
CREATE INDEX jobs_published ON jobs (published_at DESC NULLS LAST);
CREATE INDEX jobs_company ON jobs (company_name);

CREATE TABLE job_scores (
    job_id      UUID PRIMARY KEY REFERENCES jobs(id) ON DELETE CASCADE,
    score       DOUBLE PRECISION NOT NULL,
    breakdown   JSONB NOT NULL,
    computed_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX job_scores_score ON job_scores (score DESC);

CREATE TABLE resume_versions (
    id              UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    job_id          UUID REFERENCES jobs(id) ON DELETE CASCADE,
    parent_id       UUID REFERENCES resume_versions(id) ON DELETE SET NULL,
    kind            TEXT NOT NULL CHECK (kind IN ('original','tailored')),
    content         JSONB NOT NULL,          -- jobpilot_ai::TailoredResume or Profile snapshot
    grounding       JSONB,                   -- grounding report
    model           TEXT,
    edited_by_user  BOOLEAN NOT NULL DEFAULT FALSE,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX resume_versions_job ON resume_versions (job_id, created_at DESC);

CREATE TABLE emails (
    id               UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    job_id           UUID REFERENCES jobs(id) ON DELETE SET NULL,
    kind             TEXT NOT NULL CHECK (kind IN ('cold_email','recruiter_outreach','application_email','follow_up')),
    to_addr          TEXT,
    subject          TEXT NOT NULL,
    body             TEXT NOT NULL,
    attach_resume_id UUID REFERENCES resume_versions(id) ON DELETE SET NULL,
    status           TEXT NOT NULL DEFAULT 'draft' CHECK (status IN ('draft','pending_approval','sent','failed','discarded')),
    gmail_message_id TEXT,
    gmail_thread_id  TEXT,
    sent_at          TIMESTAMPTZ,
    error            TEXT,
    model            TEXT,
    created_at       TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at       TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX emails_job ON emails (job_id);

CREATE TABLE applications (
    id                 UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    job_id             UUID NOT NULL UNIQUE REFERENCES jobs(id) ON DELETE CASCADE,
    dedup_key          TEXT NOT NULL,
    status             TEXT NOT NULL DEFAULT 'discovered'
        CHECK (status IN ('discovered','shortlisted','preparing','awaiting_approval','applied','interview','rejected','offer','archived')),
    match_score        DOUBLE PRECISION,
    original_resume_id UUID REFERENCES documents(id) ON DELETE SET NULL,
    tailored_resume_id UUID REFERENCES resume_versions(id) ON DELETE SET NULL,
    cold_email_id      UUID REFERENCES emails(id) ON DELETE SET NULL,
    form_state         TEXT NOT NULL DEFAULT 'not_started'
        CHECK (form_state IN ('not_started','filled','awaiting_approval','submitted','unsupported','failed')),
    applied_at         TIMESTAMPTZ,
    follow_up_at       TIMESTAMPTZ,
    notes              TEXT NOT NULL DEFAULT '',
    created_at         TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at         TIMESTAMPTZ NOT NULL DEFAULT now()
);
-- A submitted application for the same (company,title,location) can exist only once.
CREATE UNIQUE INDEX applications_submitted_once
    ON applications (dedup_key) WHERE status IN ('applied','interview','rejected','offer');
CREATE INDEX applications_status ON applications (status);

CREATE TABLE approvals (
    id              UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    kind            TEXT NOT NULL CHECK (kind IN ('submit_application','send_email','sensitive_answer','share_profile_data')),
    application_id  UUID REFERENCES applications(id) ON DELETE CASCADE,
    job_id          UUID REFERENCES jobs(id) ON DELETE CASCADE,
    title           TEXT NOT NULL,
    payload         JSONB NOT NULL,           -- exactly what will be sent/submitted
    status          TEXT NOT NULL DEFAULT 'pending'
        CHECK (status IN ('pending','approved','rejected','executed','failed','cancelled')),
    idempotency_key TEXT NOT NULL UNIQUE,
    result          JSONB,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    decided_at      TIMESTAMPTZ,
    executed_at     TIMESTAMPTZ
);
CREATE INDEX approvals_status ON approvals (status, created_at DESC);

CREATE TABLE writing_samples (
    id         UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    source     TEXT NOT NULL CHECK (source IN ('pasted','uploaded','gmail')),
    label      TEXT,
    content    TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE writing_profile (
    id         SMALLINT PRIMARY KEY DEFAULT 1 CHECK (id = 1),
    data       JSONB NOT NULL,
    edited     BOOLEAN NOT NULL DEFAULT FALSE,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE tasks (
    id         UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    kind       TEXT NOT NULL,
    status     TEXT NOT NULL DEFAULT 'running' CHECK (status IN ('running','paused','completed','failed','cancelled')),
    progress   REAL NOT NULL DEFAULT 0,
    message    TEXT,
    started_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    finished_at TIMESTAMPTZ
);

CREATE TABLE notifications (
    id         UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    kind       TEXT NOT NULL,
    title      TEXT NOT NULL,
    body       TEXT NOT NULL DEFAULT '',
    route      TEXT NOT NULL DEFAULT '/',
    read       BOOLEAN NOT NULL DEFAULT FALSE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- Audit trail of external actions. Never stores resume text or secrets.
CREATE TABLE audit_log (
    id     BIGSERIAL PRIMARY KEY,
    at     TIMESTAMPTZ NOT NULL DEFAULT now(),
    event  TEXT NOT NULL,
    detail JSONB NOT NULL DEFAULT '{}'
);
