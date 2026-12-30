import type { ReactNode } from "react";
import { floraPageMetadata } from "@/lib/flora_document_title";

export const metadata = floraPageMetadata("Главная");

export default function FeedLayout({ children }: { children: ReactNode }) {
  return children;
}
