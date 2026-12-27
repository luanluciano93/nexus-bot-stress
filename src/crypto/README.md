# crypto/ — Criptografia do Protocolo Tibia

> **Navegação:** [DEVELOPMENT.md](../../DEVELOPMENT.md) (guia principal) | [ARCHITECTURE.md](../../ARCHITECTURE.md) (detalhes técnicos) | [src/README.md](../README.md) (visão geral src/) | [network/README.md](../network/README.md)

### Manutenção deste arquivo
Atualizar sempre que: chaves RSA mudarem, parâmetros XTEA mudarem, fluxo do handshake mudar, novo módulo de criptografia adicionado. Após alterar, verificar se [ARCHITECTURE.md](../../ARCHITECTURE.md) (seções crypto/) e [DEVELOPMENT.md](../../DEVELOPMENT.md) (convenções RSA/XTEA) também precisam de atualização.

Implementa as 3 camadas criptográficas do protocolo Tibia 15.30.

## Módulos

### `mod.rs` — Adler-32
- Checksum idêntico ao zlib, usado para validação de pacotes
- `adler32(data) → u32`: `a=1, b=0`, itera bytes, `return (b<<16)|a`, modulo 65521

### `rsa.rs` — RSA 1024-bit
- Usado **apenas no login** (opcode 0x0A)
- Chaves hardcoded do OpenTibia/Crystal Server: `CRYSTAL_RSA_P` × `CRYSTAL_RSA_Q` = modulus N
- Exponent E = 65537
- Encripta bloco de 128 bytes (big-endian, sem padding PKCS)
- Conteúdo do bloco RSA: XTEA key (4×u32) + session_key + character_name + timestamp + challenge

### `xtea.rs` — XTEA 32-round
- Criptografia simétrica para **todos os pacotes** após o handshake
- DELTA = 0x9E3779B9, 32 rounds
- Processa blocos de 8 bytes (Feistel network)
- Key: 4×u32 gerados aleatoriamente por sessão (enviados no bloco RSA)

## Fluxo no Handshake

```
1. Bot conecta TCP
2. Server envia challenge (0x1F): timestamp(u32) + random(u8)
3. Bot gera XTEA key = [rand_u32; 4]
4. Bot monta bloco 128 bytes: [0x00][XTEA_key][session][char][timestamp][challenge][...]
5. Bot encripta com RSA → envia como opcode 0x0A
6. Server decripta RSA, extrai XTEA key
7. Todos os pacotes seguintes: XTEA encrypt/decrypt com essa key
```

## Formato de Pacote Encriptado

```
Wire:      [u16 blockCount][u32 seqAndFlags][XTEA_encrypted_data]
Decrypted: [u8 paddingSize][payload][padding]
Payload:   data[1 .. len - paddingSize]
```

- `seqAndFlags`: bits 0-30 = sequence number (começa em 1, incrementa por pacote), bit 31 = flag zlib
