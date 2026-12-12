"""Injected into test collector processes to exercise their normal JSON entry point."""
import sys
import types


class BusError(Exception):
    def get_dbus_name(self):
        return "org.freedesktop.DBus.Error.Failed"


class DriverTimeout(BusError):
    def get_dbus_name(self):
        return "org.freedesktop.DBus.Python.TimeoutError"


class FakeBus:
    def get_object(self, service, path, introspect):
        assert not introspect
        if service == "net.blackshark1":
            assert path == "/net/blackshark1/Headset"
        else:
            assert service == "org.razer" and path.startswith("/org/razer")
        return path


class FakeInterface:
    def __init__(self, path, interface):
        self.path = path
        self.interface = interface

    def Get(self, interface, name, timeout):
        assert self.interface == "org.freedesktop.DBus.Properties"
        assert interface == "net.blackshark1.Headset"
        return {"Connected": scenario != "offline", "BatteryPercentage": 71}[name]

    def GetBattery(self, timeout):
        assert self.interface == "net.blackshark1.Headset" and scenario != "offline"
        if scenario == "cached":
            raise BusError("Device busy")
        return 84, True

    def getDevices(self, timeout):
        assert self.interface == "razer.devices"
        return ["A", "B", "wired"]

    def Introspect(self, timeout):
        assert self.interface == "org.freedesktop.DBus.Introspectable"
        if self.path.endswith("/wired"):
            return "<node/>"
        return """<node><interface name="razer.device.power">
            <method name="getBattery"/><method name="isCharging"/>
            </interface></node>"""

    def getDeviceName(self, timeout):
        assert self.interface == "razer.device.misc"
        return "Basilisk V3 Pro"

    def getDeviceType(self, timeout):
        return "mouse"

    def getBattery(self, timeout):
        assert self.interface == "razer.device.power"
        if self.path.endswith("/A") and scenario in ("timeout", "charging_only"):
            raise DriverTimeout("Connection timed out")
        if self.path.endswith("/A") and scenario == "unexpected":
            raise BusError("Unexpected driver failure")
        return 65.8 if self.path.endswith("/A") else -1

    def isCharging(self, timeout):
        if self.path.endswith("/A") and scenario == "timeout":
            raise DriverTimeout("Connection timed out")
        return False


sys.modules["dbus"] = types.SimpleNamespace(
    SessionBus=FakeBus, Interface=FakeInterface, DBusException=BusError
)
