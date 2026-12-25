// SPDX-License-Identifier: MIT
/** A picture the bundler puts into the bundle, as a data address. */
declare module '*.png?inline' {
  const address: string;
  export default address;
}
