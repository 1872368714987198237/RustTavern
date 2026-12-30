import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

// The `/api/v1` route table has three copies that must not drift: the axum
// `routes()` function, the reference in docs/api/v1.md, and the smoke script
// that exercises a running server. This test keeps them equal.

const REPO_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const read = (relative) => fs.readFileSync(path.join(REPO_ROOT, relative), 'utf8');

const ROUTER_LINE = /\.route\(\s*"([^"]+)"\s*,\s*axum::routing::(get|post|put|patch|delete|any)\(/g;

function routesFromSource() {
    const source = read('crates/rusttavern/src/server/api/mod.rs');
    const start = source.indexOf('pub fn routes()');
    const end = source.indexOf('\n}\n', start);
    const body = source.slice(start, end);
    return [...body.matchAll(ROUTER_LINE)].map((match) => ({
        method: match[2] === 'any' ? 'ANY' : match[2].toUpperCase(),
        path: match[1],
    }));
}

function routesFromDoc() {
    const doc = read('docs/api/v1.md');
    const table = doc.slice(doc.indexOf('## 路由'), doc.indexOf('### 流的格式'));
    return [...table.matchAll(/^\| `(GET|POST|PUT|PATCH|DELETE) (\/api\/v1[^\s`]*)`/gm)].map((match) => ({
        method: match[1],
        path: match[2],
    }));
}

/** Path parameters and template holes become `{}`, so `/api/v1/characters/{name}` and
 * `/api/v1/characters/${encode(name)}` compare equal. Applied to a whole file it
 * would eat code braces, hence `normaliseRoute` for single paths only. */
const normaliseRoute = (routePath) => routePath.replace(/\$\{[^}]*\}/g, '{}').replace(/\{[^}]*\}/g, '{}');
const routeKey = (route) => `${route.method} ${normaliseRoute(route.path)}`;

test('every route of the facade lives under /api/v1 and is registered once', () => {
    const routes = routesFromSource();
    assert.ok(routes.length >= 16, `expected the facade to have its routes, found ${routes.length}`);
    for (const route of routes) {
        assert.ok(route.path.startsWith('/api/v1/'), `${route.path} is outside /api/v1`);
    }
    const keys = routes.map(routeKey);
    assert.equal(new Set(keys).size, keys.length, 'no duplicate method + path');
});

test('the reference lists exactly the routes the router registers', () => {
    assert.deepEqual(routesFromDoc().map(routeKey).sort(), routesFromSource().map(routeKey).sort());
});

test('the facade is merged before the /api catch-all and covered by the CSRF rule', () => {
    const router = read('crates/rusttavern/src/server/router/mod.rs');
    const mergeMatch = router.match(/\.merge\(\s*crate::server::api::routes\(\)/);
    const merge = mergeMatch ? mergeMatch.index : -1;
    const catchAll = router.indexOf('.route("/api/{*path}", axum::routing::any(api_route_not_found))');
    assert.ok(merge > 0, 'the facade is merged into the main router');
    assert.ok(catchAll > merge, 'literal /api/v1 routes win over the /api/{*path} catch-all');

    const security = read('crates/rusttavern/src/server/security.rs');
    assert.match(security, /path\.starts_with\("\/api\/v1\/"\)/, 'writes under /api/v1 are CSRF-protected');
    assert.match(security, /path\.starts_with\("\/api\/v1\/stream\/"\)/, 'stream subscriptions are CSRF-protected');
});

test('the smoke script exercises every data route of the reference', () => {
    const smokeDir = path.join(REPO_ROOT, 'scripts/smoke');
    const smoke = [
        read('scripts/api-v1-smoke.mjs'),
        ...fs
            .readdirSync(smokeDir)
            .filter((name) => name.endsWith('.mjs'))
            .map((name) => read(path.join('scripts/smoke', name))),
    ]
        .join('\n')
        .replace(/\$\{[^}]*\}/g, '{}');
    for (const route of routesFromDoc()) {
        if (route.path.endsWith('/events') || route.path.endsWith('/stream/{stream_id}') || route.path.endsWith('/health')) {
            continue;
        }
        assert.ok(
            smoke.includes(normaliseRoute(route.path)),
            `scripts/api-v1-smoke.mjs never requests ${route.path}`,
        );
    }
});
