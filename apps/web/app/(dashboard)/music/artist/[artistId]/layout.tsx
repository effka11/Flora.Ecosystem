import type { ReactNode } from "react";
import { floraPageMetadata } from "@/lib/flora_document_title";

export const metadata = floraPageMetadata("Артист");

export default function MusicArtistLayout({ children }: { children: ReactNode }) {
  return children;
}
