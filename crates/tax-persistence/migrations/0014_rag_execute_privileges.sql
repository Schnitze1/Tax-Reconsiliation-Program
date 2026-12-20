GRANT EXECUTE ON FUNCTION public.vector_in(cstring, oid, integer) TO tax_app;
GRANT EXECUTE ON FUNCTION public.vector_out(vector) TO tax_app;
GRANT EXECUTE ON FUNCTION public.cosine_distance(vector, vector) TO tax_app;
GRANT EXECUTE ON FUNCTION public.vector(vector, integer, boolean) TO tax_app;
