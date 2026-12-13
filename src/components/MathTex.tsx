import * as React from "react";
import katex from "katex";
import "katex/dist/katex.min.css";
import { cn } from "@/lib/utils";

/** KaTeX inline formula rendered synchronously with zero layout flash. */
export function MathTex({ tex, className }: { tex: string; className?: string }) {
  const html = React.useMemo(
    () => katex.renderToString(tex, { throwOnError: false, strict: false }),
    [tex]
  );
  return <span className={cn("ns-math", className)} dangerouslySetInnerHTML={{ __html: html }} />;
}
