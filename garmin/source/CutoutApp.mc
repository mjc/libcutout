import Toybox.Application;
import Toybox.Attention;
import Toybox.Communications;
import Toybox.Graphics;
import Toybox.Lang;
import Toybox.System;
import Toybox.WatchUi;

class CutoutApp extends Application.AppBase {
    var _timer;

    function initialize() {
        AppBase.initialize();
        Application.Storage.setValue("connected", false);
        Application.Storage.setValue("fresh", false);
        Application.Storage.setValue("speed", null);
        Application.Storage.setValue("battery", null);
        Application.Storage.setValue("headroom", null);
        Application.Storage.setValue("alert", null);
        Communications.registerForPhoneAppMessages(method(:onPhoneMessage));
        _timer = new WatchUi.Timer();
        _timer.start(method(:onTimer), 500, true);
    }

    function getInitialView() {
        return [ new CutoutView(), new CutoutDelegate() ];
    }

    function onPhoneMessage(message as Communications.PhoneAppMessage) as Void {
        var data = message.data;
        if (!(data instanceof Lang.Dictionary)) {
            return;
        }
        if (data.get("type") == "alert") {
            var alert = data.get("alert");
            if (alert != null) {
                Application.Storage.setValue("alert", alert);
                Attention.vibrate([ new Attention.VibeProfile(60, 450) ]);
            }
            WatchUi.requestUpdate();
            return;
        }
        Application.Storage.setValue("connected", data.get("connected"));
        Application.Storage.setValue("fresh", data.get("fresh"));
        Application.Storage.setValue("speed", data.get("speed"));
        Application.Storage.setValue("battery", data.get("battery"));
        Application.Storage.setValue("duty", data.get("duty"));
        Application.Storage.setValue("headroom", data.get("headroom"));
        Application.Storage.setValue("receivedAt", System.getTimer());
        Application.Storage.setValue("alert", null);
        WatchUi.requestUpdate();
    }

    function onTimer() as Void {
        var receivedAt = Application.Storage.getValue("receivedAt");
        if (receivedAt == null || System.getTimer() - receivedAt > 3000) {
            Application.Storage.setValue("fresh", false);
        }
        WatchUi.requestUpdate();
    }
}

class CutoutView extends WatchUi.View {
    function onUpdate(dc as Graphics.Dc) as Void {
        var connected = Application.Storage.getValue("connected");
        var fresh = Application.Storage.getValue("fresh");
        var status = connected == true && fresh == true ? "LIVE RIDE" : (connected == true ? "STALE" : "DISCONNECTED");
        var speed = Application.Storage.getValue("speed");
        var battery = Application.Storage.getValue("battery");
        var duty = Application.Storage.getValue("duty");
        var alert = Application.Storage.getValue("alert");
        var headroom = Application.Storage.getValue("headroom");
        dc.setColor(Graphics.COLOR_WHITE, Graphics.COLOR_BLACK);
        dc.clear();
        dc.drawText(dc.getWidth() / 2, 12, Graphics.FONT_SMALL, status, Graphics.TEXT_JUSTIFY_CENTER);
        dc.drawText(dc.getWidth() / 2, dc.getHeight() / 2 - 28, Graphics.FONT_LARGE,
            speed == null ? "-- mph" : speed.toString() + " mph", Graphics.TEXT_JUSTIFY_CENTER);
        dc.setColor(Graphics.COLOR_GREEN, Graphics.COLOR_BLACK);
        dc.drawText(dc.getWidth() / 2, dc.getHeight() / 2 + 16,
            Graphics.FONT_SMALL, battery == null ? "--% battery" : battery.toString() + "% battery", Graphics.TEXT_JUSTIFY_CENTER);
        dc.setColor(Graphics.COLOR_LT_GRAY, Graphics.COLOR_BLACK);
        dc.drawText(dc.getWidth() / 2, dc.getHeight() / 2 + 38,
            Graphics.FONT_SMALL, headroom == null ? "-- margin" : headroom.toString() + "% margin", Graphics.TEXT_JUSTIFY_CENTER);
        if (alert != null) {
            dc.setColor(Graphics.COLOR_RED, Graphics.COLOR_BLACK);
            dc.drawText(dc.getWidth() / 2, dc.getHeight() - 20,
                Graphics.FONT_XTINY, alert.toString(), Graphics.TEXT_JUSTIFY_CENTER);
        }
    }
}

class CutoutDelegate extends WatchUi.BehaviorDelegate {
    function initialize() {
        BehaviorDelegate.initialize();
    }
}
