// Dev-only: overwrite VistaDB 3.5's WMI/VB free-memory probe body in place with `ldc.i8 1GB; ret`
// (byte patch, so metadata/tokens/obfuscator data stay untouched).
using Mono.Cecil; using Mono.Cecil.Cil;
var bytes = File.ReadAllBytes(args[0]);
var asm = AssemblyDefinition.ReadAssembly(new MemoryStream(bytes));
IEnumerable<TypeDefinition> All(IEnumerable<TypeDefinition> ts) => ts.SelectMany(t => new[]{t}.Concat(All(t.NestedTypes)));
var m = All(asm.MainModule.Types).SelectMany(t => t.Methods).Single(m => m.HasBody && m.Body.Instructions.Any(i => i.OpCode == OpCodes.Ldstr && (string)i.Operand == "SELECT * FROM Win32_OperatingSystem"));
int rva = m.RVA;
// map RVA -> file offset via section headers
int pe = BitConverter.ToInt32(bytes, 0x3c); int nsec = BitConverter.ToUInt16(bytes, pe + 6); int optSize = BitConverter.ToUInt16(bytes, pe + 20);
int sec = pe + 24 + optSize; int off = -1;
for (int s = 0; s < nsec; s++, sec += 40) { int va = BitConverter.ToInt32(bytes, sec + 12), vs = BitConverter.ToInt32(bytes, sec + 8), raw = BitConverter.ToInt32(bytes, sec + 20); if (rva >= va && rva < va + vs) off = rva - va + raw; }
Console.WriteLine($"{m.FullName} RVA=0x{rva:X} file=0x{off:X} hdr=0x{bytes[off]:X2}");
if ((bytes[off] & 3) != 3) throw new Exception("expected fat header");
int oldSize = BitConverter.ToInt32(bytes, off + 4);
// fat header: flags/size 0x3003 (fat, size 3 dwords, no MoreSects/InitLocals), maxstack 1, codesize 10, localsig 0
var hdr = new byte[] { 0x03, 0x30, 0x01, 0x00, 10, 0, 0, 0, 0, 0, 0, 0 };
Buffer.BlockCopy(hdr, 0, bytes, off, 12);
bytes[off + 12] = 0x21; Buffer.BlockCopy(BitConverter.GetBytes(1L << 30), 0, bytes, off + 13, 8); bytes[off + 21] = 0x2A;
for (int i = off + 22; i < off + 12 + oldSize; i++) bytes[i] = 0x00; // nop-fill remainder
File.WriteAllBytes(args[1], bytes); Console.WriteLine($"patched (old code size {oldSize})");
