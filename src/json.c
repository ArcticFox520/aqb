#include "qb.h"

#include <ctype.h>
#include <math.h>

#define JSON_MAX_DEPTH 64
#define JSON_MAX_NODES 200000
#define JSON_MAX_STRING (4 * 1024 * 1024)

typedef struct {
    const char *p;
    const char *end;
    char *err;
    int depth;
    int nodes;
} JP;

static void jerr(JP *j, const char *msg)
{
    if (!j->err)
        j->err = xstrdup(msg);
}

static void skip_ws(JP *j)
{
    while (j->p < j->end &&
           (*j->p == ' ' || *j->p == '\t' || *j->p == '\n' || *j->p == '\r'))
        j->p++;
}

static Json *jnew(JType t)
{
    Json *v = xcalloc(1, sizeof(*v));
    v->t = t;
    return v;
}

Json *json_obj_new(void)
{
    return jnew(J_OBJ);
}

Json *json_arr_new(void)
{
    return jnew(J_ARR);
}

Json *json_new_str(const char *s)
{
    Json *v = jnew(J_STR);
    v->s = xstrdup(s ? s : "");
    v->slen = strlen(v->s);
    return v;
}

void json_free(Json *j)
{
    if (!j)
        return;
    if (j->t == J_STR)
        free(j->s);
    if (j->keys) {
        for (size_t i = 0; i < j->n; i++)
            free(j->keys[i]);
        free(j->keys);
    }
    if (j->items) {
        for (size_t i = 0; i < j->n; i++)
            json_free(j->items[i]);
        free(j->items);
    }
    free(j);
}

static void jpush(Json *v, char *key, Json *child)
{
    if (v->n == v->cap) {
        v->cap = v->cap ? v->cap * 2 : 4;
        v->items = xrealloc(v->items, v->cap * sizeof(Json *));
        if (v->t == J_OBJ)
            v->keys = xrealloc(v->keys, v->cap * sizeof(char *));
    }
    v->items[v->n] = child;
    if (v->t == J_OBJ)
        v->keys[v->n] = key;
    v->n++;
}

static int read_hex4(JP *j, unsigned *out)
{
    if (j->end - j->p < 4)
        return 0;
    unsigned v = 0;
    for (int i = 0; i < 4; i++) {
        char c = j->p[i];
        int d;
        if (c >= '0' && c <= '9')
            d = c - '0';
        else if (c >= 'a' && c <= 'f')
            d = c - 'a' + 10;
        else if (c >= 'A' && c <= 'F')
            d = c - 'A' + 10;
        else
            return 0;
        v = v * 16 + (unsigned)d;
    }
    j->p += 4;
    *out = v;
    return 1;
}

static void utf8_put(Sb *b, unsigned cp)
{
    if (cp < 0x80) {
        sb_putc(b, (char)cp);
    } else if (cp < 0x800) {
        sb_putc(b, (char)(0xC0 | (cp >> 6)));
        sb_putc(b, (char)(0x80 | (cp & 0x3F)));
    } else if (cp < 0x10000) {
        sb_putc(b, (char)(0xE0 | (cp >> 12)));
        sb_putc(b, (char)(0x80 | ((cp >> 6) & 0x3F)));
        sb_putc(b, (char)(0x80 | (cp & 0x3F)));
    } else {
        sb_putc(b, (char)(0xF0 | (cp >> 18)));
        sb_putc(b, (char)(0x80 | ((cp >> 12) & 0x3F)));
        sb_putc(b, (char)(0x80 | ((cp >> 6) & 0x3F)));
        sb_putc(b, (char)(0x80 | (cp & 0x3F)));
    }
}

static char *parse_string(JP *j)
{
    /* assumes *p == '"' */
    if (j->p >= j->end || *j->p != '"') {
        jerr(j, "expected string");
        return NULL;
    }
    j->p++;
    Sb b;
    sb_init(&b);
    while (j->p < j->end) {
        unsigned char c = (unsigned char)*j->p;
        if (c == '"') {
            j->p++;
            if (!b.p)
                return xstrdup("");
            return b.p;
        }
        if (c == '\\') {
            j->p++;
            if (j->p >= j->end) {
                jerr(j, "bad escape");
                goto fail;
            }
            char e = *j->p++;
            switch (e) {
            case '"': sb_putc(&b, '"'); break;
            case '\\': sb_putc(&b, '\\'); break;
            case '/': sb_putc(&b, '/'); break;
            case 'b': sb_putc(&b, '\b'); break;
            case 'f': sb_putc(&b, '\f'); break;
            case 'n': sb_putc(&b, '\n'); break;
            case 'r': sb_putc(&b, '\r'); break;
            case 't': sb_putc(&b, '\t'); break;
            case 'u': {
                unsigned cp;
                if (!read_hex4(j, &cp)) {
                    jerr(j, "bad unicode escape");
                    goto fail;
                }
                if (cp >= 0xD800 && cp <= 0xDBFF && j->end - j->p >= 6 &&
                    j->p[0] == '\\' && j->p[1] == 'u') {
                    j->p += 2;
                    unsigned lo;
                    if (read_hex4(j, &lo) && lo >= 0xDC00 && lo <= 0xDFFF) {
                        cp = 0x10000 + ((cp - 0xD800) << 10) + (lo - 0xDC00);
                    } else {
                        jerr(j, "bad surrogate pair");
                        goto fail;
                    }
                }
                utf8_put(&b, cp);
                break;
            }
            default:
                jerr(j, "bad escape");
                goto fail;
            }
            continue;
        }
        if (c < 0x20) {
            jerr(j, "control character in string");
            goto fail;
        }
        sb_putc(&b, (char)c);
        j->p++;
        if (b.len > JSON_MAX_STRING) {
            jerr(j, "string too long");
            goto fail;
        }
    }
    jerr(j, "unterminated string");
fail:
    sb_free(&b);
    return NULL;
}

static Json *parse_value(JP *j);

static Json *parse_number(JP *j)
{
    const char *start = j->p;
    if (j->p < j->end && (*j->p == '-' || *j->p == '+'))
        j->p++;
    int digits = 0;
    while (j->p < j->end && isdigit((unsigned char)*j->p)) {
        j->p++;
        digits++;
    }
    if (j->p < j->end && *j->p == '.') {
        j->p++;
        while (j->p < j->end && isdigit((unsigned char)*j->p)) {
            j->p++;
            digits++;
        }
    }
    if (!digits) {
        jerr(j, "invalid number");
        return NULL;
    }
    if (j->p < j->end && (*j->p == 'e' || *j->p == 'E')) {
        j->p++;
        if (j->p < j->end && (*j->p == '-' || *j->p == '+'))
            j->p++;
        while (j->p < j->end && isdigit((unsigned char)*j->p))
            j->p++;
    }
    char *tmp = xstrndup(start, (size_t)(j->p - start));
    char *endp = NULL;
    double d = strtod(tmp, &endp);
    int ok = endp && *endp == '\0';
    free(tmp);
    if (!ok) {
        jerr(j, "invalid number");
        return NULL;
    }
    Json *v = jnew(J_NUM);
    v->num = d;
    return v;
}

static Json *parse_array(JP *j)
{
    Json *arr = jnew(J_ARR);
    j->p++; /* '[' */
    skip_ws(j);
    if (j->p < j->end && *j->p == ']') {
        j->p++;
        return arr;
    }
    for (;;) {
        Json *v = parse_value(j);
        if (!v)
            goto fail;
        jpush(arr, NULL, v);
        skip_ws(j);
        if (j->p < j->end && *j->p == ',') {
            j->p++;
            skip_ws(j);
            continue;
        }
        if (j->p < j->end && *j->p == ']') {
            j->p++;
            return arr;
        }
        jerr(j, "expected ',' or ']'");
        goto fail;
    }
fail:
    json_free(arr);
    return NULL;
}

static Json *parse_object(JP *j)
{
    Json *obj = jnew(J_OBJ);
    j->p++; /* '{' */
    skip_ws(j);
    if (j->p < j->end && *j->p == '}') {
        j->p++;
        return obj;
    }
    for (;;) {
        skip_ws(j);
        if (j->p >= j->end || *j->p != '"') {
            jerr(j, "expected object key");
            goto fail;
        }
        char *key = parse_string(j);
        if (!key)
            goto fail;
        skip_ws(j);
        if (j->p >= j->end || *j->p != ':') {
            free(key);
            jerr(j, "expected ':'");
            goto fail;
        }
        j->p++;
        skip_ws(j);
        Json *v = parse_value(j);
        if (!v) {
            free(key);
            goto fail;
        }
        /* last duplicate wins: replace existing */
        Json *old = jobj_get(obj, key);
        if (old) {
            for (size_t i = 0; i < obj->n; i++) {
                if (obj->keys[i] && strcmp(obj->keys[i], key) == 0) {
                    json_free(obj->items[i]);
                    obj->items[i] = v;
                    free(key);
                    break;
                }
            }
        } else {
            jpush(obj, key, v);
        }
        skip_ws(j);
        if (j->p < j->end && *j->p == ',') {
            j->p++;
            continue;
        }
        if (j->p < j->end && *j->p == '}') {
            j->p++;
            return obj;
        }
        jerr(j, "expected ',' or '}'");
        goto fail;
    }
fail:
    json_free(obj);
    return NULL;
}

static Json *parse_literal(JP *j, const char *lit, JType t, int b)
{
    size_t n = strlen(lit);
    if ((size_t)(j->end - j->p) < n || memcmp(j->p, lit, n) != 0) {
        jerr(j, "invalid literal");
        return NULL;
    }
    j->p += n;
    Json *v = jnew(t);
    v->b = b;
    return v;
}

static Json *parse_value(JP *j)
{
    if (++j->nodes > JSON_MAX_NODES) {
        jerr(j, "too many values");
        return NULL;
    }
    if (j->depth > JSON_MAX_DEPTH) {
        jerr(j, "nesting too deep");
        return NULL;
    }
    skip_ws(j);
    if (j->p >= j->end) {
        jerr(j, "unexpected end of input");
        return NULL;
    }
    char c = *j->p;
    if (c == '{') {
        j->depth++;
        Json *v = parse_object(j);
        j->depth--;
        return v;
    }
    if (c == '[') {
        j->depth++;
        Json *v = parse_array(j);
        j->depth--;
        return v;
    }
    if (c == '"') {
        char *s = parse_string(j);
        if (!s)
            return NULL;
        Json *v = jnew(J_STR);
        v->s = s;
        v->slen = strlen(s);
        return v;
    }
    if (c == 't')
        return parse_literal(j, "true", J_BOOL, 1);
    if (c == 'f')
        return parse_literal(j, "false", J_BOOL, 0);
    if (c == 'n')
        return parse_literal(j, "null", J_NULL, 0);
    if (c == '-' || c == '+' || isdigit((unsigned char)c))
        return parse_number(j);
    jerr(j, "unexpected character");
    return NULL;
}

Json *json_parse(const char *text, size_t len, char **err)
{
    if (err)
        *err = NULL;
    if (!text)
        return NULL;
    JP j;
    memset(&j, 0, sizeof(j));
    j.p = text;
    j.end = text + len;
    Json *v = parse_value(&j);
    if (v) {
        skip_ws(&j);
        if (j.p != j.end) {
            jerr(&j, "trailing characters");
            json_free(v);
            v = NULL;
        }
    }
    if (!v && err) {
        *err = j.err ? j.err : xstrdup("invalid JSON");
        j.err = NULL;
    }
    free(j.err);
    return v;
}

void json_obj_set(Json *obj, const char *key, Json *val)
{
    if (!obj || obj->t != J_OBJ || !val)
        return;
    for (size_t i = 0; i < obj->n; i++) {
        if (obj->keys[i] && strcmp(obj->keys[i], key) == 0) {
            json_free(obj->items[i]);
            obj->items[i] = val;
            return;
        }
    }
    jpush(obj, xstrdup(key), val);
}

void json_obj_set_str(Json *obj, const char *key, const char *val)
{
    Json *v = jnew(J_STR);
    v->s = xstrdup(val ? val : "");
    v->slen = strlen(v->s);
    json_obj_set(obj, key, v);
}

void json_obj_set_int(Json *obj, const char *key, long long n)
{
    Json *v = jnew(J_NUM);
    v->num = (double)n;
    json_obj_set(obj, key, v);
}

void json_obj_set_bool(Json *obj, const char *key, int b)
{
    Json *v = jnew(J_BOOL);
    v->b = b ? 1 : 0;
    json_obj_set(obj, key, v);
}

Json *json_obj_new_str(const char *key, const char *val)
{
    Json *o = json_obj_new();
    json_obj_set_str(o, key, val);
    return o;
}

void json_arr_push(Json *arr, Json *val)
{
    if (!arr || arr->t != J_ARR || !val)
        return;
    jpush(arr, NULL, val);
}

void json_arr_remove(Json *arr, size_t idx)
{
    if (!arr || idx >= arr->n)
        return;
    json_free(arr->items[idx]);
    memmove(arr->items + idx, arr->items + idx + 1,
            (arr->n - idx - 1) * sizeof(Json *));
    arr->n--;
}

Json *jobj_get(const Json *j, const char *key)
{
    if (!j || j->t != J_OBJ || !key)
        return NULL;
    for (size_t i = 0; i < j->n; i++) {
        if (j->keys[i] && strcmp(j->keys[i], key) == 0)
            return j->items[i];
    }
    return NULL;
}

const char *jstr(const Json *j, const char *key, const char *def)
{
    Json *v = jobj_get(j, key);
    if (v && v->t == J_STR)
        return v->s;
    return def;
}

long long jint(const Json *j, const char *key, long long def)
{
    Json *v = jobj_get(j, key);
    if (v && v->t == J_NUM)
        return (long long)v->num;
    if (v && v->t == J_BOOL)
        return v->b;
    if (v && v->t == J_STR) {
        long long x;
        if (str_to_ll(v->s, &x))
            return x;
    }
    return def;
}

double jnum(const Json *j, const char *key, double def)
{
    Json *v = jobj_get(j, key);
    if (v && v->t == J_NUM)
        return v->num;
    return def;
}

int jbool(const Json *j, const char *key, int def)
{
    Json *v = jobj_get(j, key);
    if (v && v->t == J_BOOL)
        return v->b;
    if (v && v->t == J_NUM)
        return v->num != 0;
    return def;
}

Json *jarr(const Json *j, const char *key)
{
    Json *v = jobj_get(j, key);
    return v && v->t == J_ARR ? v : NULL;
}

Json *jidx(const Json *j, size_t i)
{
    if (!j || j->t != J_ARR || i >= j->n)
        return NULL;
    return j->items[i];
}

size_t jlen(const Json *j)
{
    if (!j)
        return 0;
    if (j->t == J_ARR || j->t == J_OBJ)
        return j->n;
    return 0;
}

static void dump_value(Sb *b, const Json *j)
{
    if (!j) {
        sb_append(b, "null");
        return;
    }
    switch (j->t) {
    case J_NULL: sb_append(b, "null"); break;
    case J_BOOL: sb_append(b, j->b ? "true" : "false"); break;
    case J_NUM: {
        double d = j->num;
        if (d == (double)(long long)d && fabs(d) < 1e15)
            sb_appendf(b, "%lld", (long long)d);
        else
            sb_appendf(b, "%.17g", d);
        break;
    }
    case J_STR: sb_json_strn(b, j->s, j->slen); break;
    case J_ARR:
        sb_putc(b, '[');
        for (size_t i = 0; i < j->n; i++) {
            if (i)
                sb_putc(b, ',');
            dump_value(b, j->items[i]);
        }
        sb_putc(b, ']');
        break;
    case J_OBJ:
        sb_putc(b, '{');
        for (size_t i = 0; i < j->n; i++) {
            if (i)
                sb_putc(b, ',');
            sb_json_str(b, j->keys[i]);
            sb_putc(b, ':');
            dump_value(b, j->items[i]);
        }
        sb_putc(b, '}');
        break;
    }
}

Json *json_clone(const Json *j)
{
    if (!j)
        return NULL;
    Json *n = xcalloc(1, sizeof(*n));
    n->t = j->t;
    n->b = j->b;
    n->num = j->num;
    if (j->t == J_STR) {
        n->s = xstrdup(j->s ? j->s : "");
        n->slen = j->slen;
    }
    if (j->t == J_ARR || j->t == J_OBJ) {
        for (size_t i = 0; i < j->n; i++) {
            Json *child = json_clone(j->items[i]);
            if (j->t == J_OBJ)
                json_obj_set(n, j->keys[i] ? j->keys[i] : "", child);
            else
                json_arr_push(n, child);
        }
    }
    return n;
}

char *json_dump(const Json *j)
{
    Sb b;
    sb_init(&b);
    dump_value(&b, j);
    if (!b.p)
        return xstrdup("null");
    return b.p;
}
