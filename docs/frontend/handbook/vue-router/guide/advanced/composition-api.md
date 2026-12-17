# Vue Router and the Composition API

The introduction of Vue's [Composition API](https://vuejs.org/guide/extras/composition-api-faq.html) opened up new possibilities, but to be able to get the full potential out of Vue Router, we will need to use a few new functions to replace access to `this` and in-component navigation guards.

## Accessing the Router and current Route inside `setup`

Because we don't have access to `this` inside of `setup`, we cannot directly access `this.$router` or `this.$route`. Instead, we use the `useRouter` and `useRoute` composables:

```vue
<script setup>
import { useRouter, useRoute } from 'vue-router'

const router = useRouter()
const route = useRoute()

function pushWithQuery(query) {
  router.push({
    name: 'search',
    query: {
      ...route.query,
      ...query,
    },
  })
}
</script>
```

The `route` object is a reactive object. In most scenarios, you should **avoid watching the whole `route`** object. Instead, you can directly watch the properties you are expecting to change:

```vue
<script setup>
import { useRoute } from 'vue-router'
import { ref, watch } from 'vue'

const route = useRoute()
const userData = ref()

// fetch the user information when params change
watch(
  () => route.params.id,
  async newId => {
    userData.value = await fetchUser(newId)
  }
)
</script>
```

Note we still have access to `$router` and `$route` in templates, so there's no need to use `useRouter` or `useRoute` if we only need those objects in the template.

## Navigation Guards

Vue Router exposes update and leave guards as Composition API functions:

```vue
<script setup>
import { onBeforeRouteLeave, onBeforeRouteUpdate } from 'vue-router'
import { ref } from 'vue'

// same as beforeRouteLeave option but with no access to `this`
onBeforeRouteLeave((to, from) => {
  const answer = window.confirm(
    'Do you really want to leave? you have unsaved changes!'
  )
  // cancel the navigation and stay on the same page
  if (!answer) return false
})

const userData = ref()

// same as beforeRouteUpdate option but with no access to `this`
onBeforeRouteUpdate(async (to, from) => {
  // only fetch the user if the id changed as maybe only the query or the hash changed
  if (to.params.id !== from.params.id) {
    userData.value = await fetchUser(to.params.id)
  }
})
</script>
```

Composition API guards can also be used in any component rendered by `<router-view>`, they don't have to be used directly on the route component like in-component guards.

## `useLink`

Vue Router exposes the internal behavior of RouterLink as a composable. It accepts a reactive object like the props of `RouterLink` and exposes low-level properties to build your own `RouterLink` component or generate custom links:

```vue
<script setup>
import { RouterLink, useLink } from 'vue-router'
import { computed } from 'vue'

const props = defineProps({
  // add @ts-ignore if using TypeScript
  ...RouterLink.props,
  inactiveClass: String,
})

const {
  // the resolved route object
  route,
  // the href to use in a link
  href,
  // boolean ref indicating if the link is active
  isActive,
  // boolean ref indicating if the link is exactly active
  isExactActive,
  // function to navigate to the link
  navigate,
} = useLink(props)

const isExternalLink = computed(
  () => typeof props.to === 'string' && props.to.startsWith('http')
)
</script>
```

Note that the RouterLink's `v-slot` gives access to the same properties as the `useLink` composable.

---

---
url: /errors/vue_router_b0032.md
description: >-
  More than one page file resolves to the same route and view, so some files are
  never used.
---

# VUE_ROUTER_B0032: Conflicting files for the same route

Code: `VUE_ROUTER_B0032`
Level: warn

## What this error means

More than one page file resolves to the same route and view. The generated route only uses one file per view, so the other files are never used. The warning lists the files that were replaced.

Pages at the same URL in different files, for example `foo.vue` and `(group)/foo.vue`, cause `VUE_ROUTER_B0036` instead.

## Why this happens

* `users.vue` and `users/_parent.vue` define the same parent component.
* `index.vue` and `index@default.vue` define the same default view.
* Multiple configured extensions, overlapping routes folders, or a custom `path` function map different files to the same route.
* Two files target the same named view, for example `index@sidebar.vue` and `index/_parent@sidebar.vue`.

## How to fix it

Keep one file per route and view.

For parent components, define either `users.vue` or `users/_parent.vue`, not both. When both exist, `users/_parent.vue` is used. Keep `users/_parent.vue` and remove `users.vue`:

```ini
src/pages/
├── users.vue # [!code --]
└── users/
    ├── _parent.vue # [!code ++]
    ├── index.vue
    └── [id].vue
```

For the default view, keep the plain file name and remove the `@default` suffix:

```ini
src/pages/
├── index.vue
└── index@default.vue # [!code --]
```

If the files must coexist, give them different paths or different named views.

## Additional context

The route tree is built while the files are scanned. Removing the file that won a conflict does not re-add the file that was replaced. Restart the dev server after removing `_parent.vue` or an `@default.vue` file while the other file still exists.

Related: [File Conventions](/file-based-routing/file-based-routing) and [VUE_ROUTER_B0033](/errors/vue_router_b0033).

## Example output

```text
[VUE_ROUTER_B0032] Conflicting files found for route "/users". Another file replaces "users.vue" in the same route, so it is never used.
├▶ fix: Remove "users.vue". Defining both a "_parent" file and a sibling file for the same route is deprecated; keep only the "_parent" file. Removing a file leaves the route tree inconsistent until the dev server restarts.
╰▶ see: https://router.vuejs.org/errors/vue_router_b0032
```

---

---
url: /errors/vue_router_b0033.md
description: A page file explicitly targets the default view with @default.
---

# VUE_ROUTER_B0033: Deprecated @default view suffix

Code: `VUE_ROUTER_B0033`
Level: deprecation

## What this error means

A page file explicitly uses `@default` to target the default view. The default view is already implied by the file name, so the suffix is redundant and deprecated.

## Why this happens

* A file is named `index@default.vue`, `users@default.vue`, or `users/_parent@default.vue`.
* A project is migrating from explicit view names to the plain file names.

## How to fix it

Remove `@default` from the file name.

```ini
src/pages/
├── index@default.vue # [!code --]
└── index.vue # [!code ++]
```

If both files exist, keep `index.vue` and delete `index@default.vue`:

```ini
src/pages/
├── index.vue
└── index@default.vue # [!code --]
```

## Additional context

The `@` suffix is still supported for actual named views, for example `index@sidebar.vue`.

Related: [VUE_ROUTER_B0032](/errors/vue_router_b0032) and [File Conventions](/file-based-routing/file-based-routing).

---
