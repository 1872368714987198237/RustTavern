declare module 'ejs' {
  interface EjsStatic {
    render(template: string, data?: Record<string, unknown>, options?: Record<string, unknown>): string;
    compile(template: string, options?: Record<string, unknown>): (data: Record<string, unknown>) => string;
  }
  const ejs: EjsStatic;
  export default ejs;
}
