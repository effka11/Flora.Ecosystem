import type { ReactNode } from "react";
import { floraPageMetadata } from "@/lib/flora_document_title";

export const metadata = floraPageMetadata("Мои сообщества");

export default function CommunitiesOwnLayout({ children }: { children: ReactNode }) {
  return children;
}
