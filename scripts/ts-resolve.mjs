// Lets the self-checks import app modules that use extensionless imports (`../lib/ambient`), as Vite allows:
// node --import ./scripts/ts-resolve.mjs scripts/check-glass.mjs
import { registerHooks } from "node:module";

registerHooks({
  resolve(specifier, context, next) {
    try {
      return next(specifier, context);
    } catch (err) {
      if (err?.code !== "ERR_MODULE_NOT_FOUND" || !/^\.\.?\//.test(specifier) || /\.[cm]?[jt]sx?$/.test(specifier)) throw err;
      return next(`${specifier}.ts`, context);
    }
  },
});
