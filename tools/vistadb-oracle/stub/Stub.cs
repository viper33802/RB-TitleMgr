// Dev-only stub: VistaDB 3.5 queries WMI free memory in a try/catch; throwing triggers its fallback.
namespace System.Management {
  public class ManagementObjectSearcher : IDisposable { public ManagementObjectSearcher(string q) { throw new PlatformNotSupportedException(); } public ManagementObjectCollection Get() => throw new PlatformNotSupportedException(); public void Dispose() {} }
  public class ManagementObjectCollection : IDisposable { public ManagementObjectEnumerator GetEnumerator() => throw new PlatformNotSupportedException(); public void Dispose() {} }
  public class ManagementObjectEnumerator : IDisposable { public bool MoveNext() => false; public ManagementBaseObject Current => null; public void Dispose() {} }
  public class ManagementBaseObject { public PropertyDataCollection Properties => null; }
  public class ManagementObject : ManagementBaseObject {}
  public class PropertyDataCollection { public PropertyData this[string n] => null; }
  public class PropertyData { public object Value => null; }
}
