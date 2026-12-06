# network/ — Pacotes de Rede

> **Navegação:** [DEVELOPMENT.md](../../DEVELOPMENT.md) (guia principal) | [ARCHITECTURE.md](../../ARCHITECTURE.md) (detalhes técnicos) | [src/README.md](../README.md) (visão geral src/) | [crypto/README.md](../crypto/README.md)

### Manutenção deste arquivo
Atualizar sempre que: novos métodos em OutputMessage/InputMessage, wire format mudar, novo tipo de dado no protocolo. Após alterar, verificar se [ARCHITECTURE.md](../../ARCHITECTURE.md) (seção network/) e [DEVELOPMENT.md](../../DEVELOPMENT.md) (protocolo/pacote wire) também precisam de atualização.

Helpers de leitura e escrita de pacotes do protocolo Tibia (little-endian).

## Módulos

### `mod.rs`
Re-exporta `pub mod message`.

### `message.rs`

#### `OutputMessage` — Escrita de pacotes (client → server)
Buffer `Vec<u8>` com métodos de append:
- `add_u8(v)`, `add_u16(v)`, `add_u32(v)` — Little-endian
- `add_bytes(&[u8])` — Raw bytes
- `add_string(s)` — Formato Tibia: `[u16 len][utf8 bytes]`
- `data() → &[u8]`, `len() → usize`

#### `InputMessage` — Leitura de pacotes (server → client)
Buffer `Vec<u8>` com cursor de posição:
- `get_u8()`, `get_u16()`, `get_u32()`, `get_u64()` — Lê e avança posição
- `get_string()` — Lê `u16 len` + `len` bytes → `String`
- `peek_u16()`, `peek_bytes(n)` — Lê sem avançar
- `skip(n)` — Pula N bytes
- `remaining()` — Bytes restantes no buffer
- `position()`, `buffer()`, `remaining_bytes()` — Acesso direto

## Formato Wire do Tibia

```
Pacote raw do TCP:
  [u16 total_size][payload]

Payload (após login):
  [u16 blockCount][u32 seqAndFlags][encrypted_data]

encrypted_data (XTEA decrypted):
  [u8 paddingSize][opcodes...][padding]

Cada opcode no payload:
  [u8 opcode_id][opcode_data...]

Strings:
  [u16 length][utf8_bytes]

Números:
  Sempre little-endian (u8, u16, u32, u64)
```

## Uso Típico

```rust
// Escrita (client → server)
let mut msg = OutputMessage::new();
msg.add_u8(0x96);           // opcode: Talk
msg.add_u8(1);              // talk type: Say
msg.add_string("exori mas"); // spell text
// → encripta com XTEA, adiciona header, envia TCP

// Leitura (server → client)
let mut msg = InputMessage::new(decrypted_data);
let opcode = msg.get_u8();   // ex: 0xA0
let hp = msg.get_u32();      // health points
let max_hp = msg.get_u32();  // max health
```
