/** Events of a stream: whatever stands after `data: `, until `[DONE]` or the end. */
export async function* events(
  body: ReadableStream<Uint8Array>,
): AsyncGenerator<any> {
  const reader = body.getReader();
  const decoder = new TextDecoder();
  let rest = "";
  try {
    for (;;) {
      const { done, value } = await reader.read();
      rest += decoder.decode(value, { stream: !done });
      const parts = rest.split("\n\n");
      rest = parts.pop()!;
      for (const part of parts)
        for (const line of part.split("\n")) {
          if (!line.startsWith("data: ")) continue; // `: wait` is only a sign of life
          const data = line.slice(6);
          if (data === "[DONE]") return;
          yield JSON.parse(data);
        }
      if (done) return;
    }
  } finally {
    reader.cancel().catch(() => {});
  }
}
