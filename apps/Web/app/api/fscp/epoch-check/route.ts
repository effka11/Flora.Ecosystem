import type { NextRequest } from "next/server";
import { proxyFscpEpochCheck } from "@/lib/floraApiProxy";

export const dynamic = "force-dynamic";

export async function POST(request: NextRequest): Promise<Response> {
  return proxyFscpEpochCheck(request);
}
