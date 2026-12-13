import { Sliders, Waveform } from "@phosphor-icons/react";
import bailianColorUrl from "@lobehub/icons-static-svg/icons/bailian-color.svg";
import deepseekColorUrl from "@lobehub/icons-static-svg/icons/deepseek-color.svg";
import doubaoColorUrl from "@lobehub/icons-static-svg/icons/doubao-color.svg";
import geminiColorUrl from "@lobehub/icons-static-svg/icons/gemini-color.svg";
import groqUrl from "@lobehub/icons-static-svg/icons/groq.svg";
import iflytekColorUrl from "@lobehub/icons-static-svg/icons/iflytekcloud-color.svg";
import openaiUrl from "@lobehub/icons-static-svg/icons/openai.svg";
import siliconcloudColorUrl from "@lobehub/icons-static-svg/icons/siliconcloud-color.svg";
import zhipuColorUrl from "@lobehub/icons-static-svg/icons/zhipu-color.svg";
import type { ProviderId } from "@/lib/types";
import { cn } from "@/lib/utils";

interface ProviderIconProps {
  provider: ProviderId;
  size?: number;
  framed?: boolean;
  className?: string;
}

const ICON_URLS: Partial<Record<ProviderId, string>> = {
  gemini: geminiColorUrl,
  siliconflow: siliconcloudColorUrl,
  dashscope: bailianColorUrl,
  deepseek: deepseekColorUrl,
  openai: openaiUrl,
  groq: groqUrl,
  doubao: doubaoColorUrl,
  zhipu: zhipuColorUrl,
  xfyun: iflytekColorUrl,
};

const MONOCHROME_PROVIDERS = new Set<ProviderId>(["openai", "groq"]);

export function ProviderIcon({
  provider,
  size = 15,
  framed = true,
  className,
}: ProviderIconProps) {
  const url = ICON_URLS[provider];
  const isMono = MONOCHROME_PROVIDERS.has(provider);

  const glyph = url ? (
    <img
      src={url}
      alt=""
      width={size}
      height={size}
      draggable={false}
      style={{ width: size, height: size }}
      className={cn(
        "shrink-0 select-none object-contain",
        isMono && "dark:invert"
      )}
    />
  ) : provider === "deepgram" ? (
    <Waveform size={size} weight="bold" className="text-foreground" />
  ) : (
    <Sliders size={size} weight="bold" className="text-muted-foreground" />
  );

  if (!framed) {
    return (
      <span
        className={cn(
          "inline-flex shrink-0 items-center justify-center",
          className
        )}
      >
        {glyph}
      </span>
    );
  }

  return (
    <span
      className={cn(
        "inline-flex shrink-0 items-center justify-center rounded-lg border border-border/60 bg-background/85",
        className
      )}
      style={{ width: size + 10, height: size + 10 }}
    >
      {glyph}
    </span>
  );
}
