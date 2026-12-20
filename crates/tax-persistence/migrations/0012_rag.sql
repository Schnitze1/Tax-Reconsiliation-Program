CREATE TABLE public.documents (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    engagement_id uuid NOT NULL REFERENCES public.engagements (id) ON DELETE CASCADE,
    original_filename text NOT NULL,
    media_type text NOT NULL,
    sha256 text NOT NULL CHECK (char_length(sha256) = 64),
    source_text text NOT NULL,
    parser_version text NOT NULL,
    uploaded_by uuid NOT NULL REFERENCES public.users (id) ON DELETE RESTRICT,
    uploaded_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (engagement_id, sha256)
);

CREATE TABLE public.document_chunks (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    engagement_id uuid NOT NULL REFERENCES public.engagements (id) ON DELETE CASCADE,
    document_id uuid NOT NULL REFERENCES public.documents (id) ON DELETE CASCADE,
    chunk_index integer NOT NULL CHECK (chunk_index >= 0),
    page_number integer,
    section_title text,
    content text NOT NULL CHECK (content <> ''),
    content_hash text NOT NULL CHECK (char_length(content_hash) = 64),
    embedding vector(3) NOT NULL,
    model_id text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (document_id, chunk_index)
);
CREATE INDEX document_chunks_engagement_document_idx
    ON public.document_chunks (engagement_id, document_id, chunk_index);

CREATE TABLE public.rag_runs (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    engagement_id uuid NOT NULL REFERENCES public.engagements (id) ON DELETE CASCADE,
    query text NOT NULL,
    model_id text NOT NULL,
    status text NOT NULL CHECK (status IN ('success', 'insufficient_evidence')),
    created_by uuid NOT NULL REFERENCES public.users (id) ON DELETE RESTRICT,
    created_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE public.rag_citations (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    run_id uuid NOT NULL REFERENCES public.rag_runs (id) ON DELETE CASCADE,
    chunk_id uuid NOT NULL REFERENCES public.document_chunks (id) ON DELETE CASCADE,
    quote text NOT NULL CHECK (quote <> ''),
    score double precision NOT NULL,
    page_number integer,
    section_title text,
    quote_verified boolean NOT NULL DEFAULT false,
    created_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (run_id, chunk_id)
);

ALTER TABLE public.documents ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.documents FORCE ROW LEVEL SECURITY;
ALTER TABLE public.document_chunks ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.document_chunks FORCE ROW LEVEL SECURITY;
ALTER TABLE public.rag_runs ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.rag_runs FORCE ROW LEVEL SECURITY;
ALTER TABLE public.rag_citations ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.rag_citations FORCE ROW LEVEL SECURITY;

CREATE POLICY documents_select ON public.documents
AS PERMISSIVE FOR SELECT TO tax_app
USING (public.app_has_engagement_access(engagement_id));
CREATE POLICY documents_insert ON public.documents
AS PERMISSIVE FOR INSERT TO tax_app
WITH CHECK (public.app_can_write_engagement(engagement_id) AND uploaded_by = public.app_current_user_id());
CREATE POLICY documents_require_valid_session ON public.documents
AS RESTRICTIVE FOR ALL TO tax_app
USING (public.app_current_user_id() IS NOT NULL)
WITH CHECK (public.app_current_user_id() IS NOT NULL);

CREATE POLICY document_chunks_select ON public.document_chunks
AS PERMISSIVE FOR SELECT TO tax_app
USING (public.app_has_engagement_access(engagement_id));
CREATE POLICY document_chunks_insert ON public.document_chunks
AS PERMISSIVE FOR INSERT TO tax_app
WITH CHECK (public.app_can_write_engagement(engagement_id));
CREATE POLICY document_chunks_require_valid_session ON public.document_chunks
AS RESTRICTIVE FOR ALL TO tax_app
USING (public.app_current_user_id() IS NOT NULL)
WITH CHECK (public.app_current_user_id() IS NOT NULL);

CREATE POLICY rag_runs_select ON public.rag_runs
AS PERMISSIVE FOR SELECT TO tax_app
USING (public.app_has_engagement_access(engagement_id));
CREATE POLICY rag_runs_insert ON public.rag_runs
AS PERMISSIVE FOR INSERT TO tax_app
WITH CHECK (public.app_can_write_engagement(engagement_id) AND created_by = public.app_current_user_id());
CREATE POLICY rag_runs_require_valid_session ON public.rag_runs
AS RESTRICTIVE FOR ALL TO tax_app
USING (public.app_current_user_id() IS NOT NULL)
WITH CHECK (public.app_current_user_id() IS NOT NULL);

CREATE POLICY rag_citations_select ON public.rag_citations
AS PERMISSIVE FOR SELECT TO tax_app
USING (EXISTS (
    SELECT FROM public.rag_runs AS r
    WHERE r.id = run_id AND public.app_has_engagement_access(r.engagement_id)
));
CREATE POLICY rag_citations_insert ON public.rag_citations
AS PERMISSIVE FOR INSERT TO tax_app
WITH CHECK (EXISTS (
    SELECT FROM public.rag_runs AS r
    WHERE r.id = run_id AND public.app_can_write_engagement(r.engagement_id)
));
CREATE POLICY rag_citations_require_valid_session ON public.rag_citations
AS RESTRICTIVE FOR ALL TO tax_app
USING (public.app_current_user_id() IS NOT NULL)
WITH CHECK (public.app_current_user_id() IS NOT NULL);

REVOKE ALL ON public.documents, public.document_chunks, public.rag_runs, public.rag_citations FROM PUBLIC;
GRANT SELECT ON public.documents, public.document_chunks, public.rag_runs, public.rag_citations TO tax_app;
GRANT INSERT (engagement_id, original_filename, media_type, sha256, source_text, parser_version, uploaded_by)
    ON public.documents TO tax_app;
GRANT INSERT (engagement_id, document_id, chunk_index, page_number, section_title, content, content_hash, embedding, model_id)
    ON public.document_chunks TO tax_app;
GRANT INSERT (engagement_id, query, model_id, status, created_by)
    ON public.rag_runs TO tax_app;
GRANT INSERT (run_id, chunk_id, quote, score, page_number, section_title, quote_verified)
    ON public.rag_citations TO tax_app;

GRANT EXECUTE ON FUNCTION public.vector_in(cstring, oid, integer) TO tax_app;
GRANT EXECUTE ON FUNCTION public.vector_out(vector) TO tax_app;
GRANT EXECUTE ON FUNCTION public.cosine_distance(vector, vector) TO tax_app;
GRANT EXECUTE ON FUNCTION public.vector(vector, integer, boolean) TO tax_app;
