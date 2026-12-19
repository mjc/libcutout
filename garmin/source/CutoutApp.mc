import Toybox.Application;
import Toybox.Attention;
import Toybox.Communications;
import Toybox.Graphics;
import Toybox.Lang;
import Toybox.System;
import Toybox.Time;
import Toybox.Timer;
import Toybox.WatchUi;

class CutoutApp extends Application.AppBase {
    var _timer;
    var _alertExpiresAt = 0;
    var _rideExpiresAt = 0;

    function initialize() {
        AppBase.initialize();
        Application.Storage.setValue("connected", false);
        Application.Storage.setValue("fresh", false);
        Application.Storage.setValue("speed", null);
        Application.Storage.setValue("speedUnit", "mph");
        Application.Storage.setValue("battery", null);
        Application.Storage.setValue("headroom", null);
        Application.Storage.setValue("alert", null);
        Application.Storage.setValue("receivedAt", null);
        Application.Storage.setValue("rideExpiresAt", 0);
        Communications.registerForPhoneAppMessages(method(:onPhoneMessage));
        _timer = new Timer.Timer();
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
        var messageType = data.get("type");
        if ("alert".equals(messageType)) {
            var alert = data.get("alert");
            var createdAtSeconds = data.get("createdAtEpochSeconds");
            var nowEpochSeconds = Time.now().value().toLong();
            var ageSeconds = createdAtSeconds == null ? null : nowEpochSeconds - createdAtSeconds.toLong();
            if (alert != null && ageSeconds != null && ageSeconds >= -5 && ageSeconds <= 5) {
                var effectiveAge = ageSeconds < 0 ? 0 : ageSeconds;
                var remainingAlertMs = 4000 - effectiveAge * 1000;
                if (remainingAlertMs < 1000) {
                    remainingAlertMs = 1000;
                }
                Application.Storage.setValue("alert", alert);
                _alertExpiresAt = System.getTimer() + remainingAlertMs;
                Attention.vibrate([ new Attention.VibeProfile(60, 450) ]);
                WatchUi.requestUpdate();
            }
            return;
        }
        if (!"ride".equals(messageType)) {
            return;
        }
        Application.Storage.setValue("connected", data.get("connected"));
        var publishedAtSeconds = data.get("publishedAtEpochSeconds");
        var nowEpochSeconds = Time.now().value().toLong();
        var ageSeconds = publishedAtSeconds == null ? null : nowEpochSeconds - publishedAtSeconds.toLong();
        // Both timestamps have one-second precision. Allow bounded clock skew and
        // whole-second boundary rounding while keeping a short monotonic TTL.
        var fresh = data.get("fresh") == true && ageSeconds != null && ageSeconds >= -2 && ageSeconds <= 2;
        var remainingMs = fresh ? 1000 : 0;
        var rawSpeedUnit = data.get("speedUnit");
        var speedUnit = "mph";
        if (rawSpeedUnit instanceof Lang.String && rawSpeedUnit.length() > 0) {
            speedUnit = rawSpeedUnit;
        }
        Application.Storage.setValue("fresh", fresh);
        Application.Storage.setValue("speed", data.get("speed"));
        Application.Storage.setValue("speedUnit", speedUnit);
        Application.Storage.setValue("battery", data.get("battery"));
        Application.Storage.setValue("duty", data.get("duty"));
        Application.Storage.setValue("headroom", data.get("headroom"));
        Application.Storage.setValue("receivedAt", System.getTimer());
        _rideExpiresAt = fresh ? System.getTimer() + remainingMs : 0;
        Application.Storage.setValue("rideExpiresAt", _rideExpiresAt);
        WatchUi.requestUpdate();
    }

    function onTimer() as Void {
        var receivedAt = Application.Storage.getValue("receivedAt");
        if (receivedAt == null || _rideExpiresAt == 0 || System.getTimer() >= _rideExpiresAt) {
            Application.Storage.setValue("fresh", false);
        }
        if (_alertExpiresAt != 0 && System.getTimer() >= _alertExpiresAt) {
            Application.Storage.setValue("alert", null);
            _alertExpiresAt = 0;
        }
        WatchUi.requestUpdate();
    }
}

class CutoutView extends WatchUi.View {
    function onUpdate(dc as Graphics.Dc) as Void {
        var connected = Application.Storage.getValue("connected");
        var fresh = Application.Storage.getValue("fresh");
        var now = System.getTimer();
        var rideExpiresAt = Application.Storage.getValue("rideExpiresAt");
        var live = connected == true && fresh == true && rideExpiresAt != null &&
            rideExpiresAt.toLong() != 0 && now < rideExpiresAt.toLong();
        var status = live ? "LIVE RIDE" : (connected == true ? "STALE" : "DISCONNECTED");
        var speed = live ? Application.Storage.getValue("speed") : null;
        var rawSpeedUnit = Application.Storage.getValue("speedUnit");
        var speedUnit = "mph";
        if (rawSpeedUnit instanceof Lang.String && rawSpeedUnit.length() > 0) {
            speedUnit = rawSpeedUnit;
        }
        var battery = live ? Application.Storage.getValue("battery") : null;
        var alert = Application.Storage.getValue("alert");
        var headroom = live ? Application.Storage.getValue("headroom") : null;
        dc.setColor(Graphics.COLOR_WHITE, Graphics.COLOR_BLACK);
        dc.clear();
        dc.drawText(dc.getWidth() / 2, 12, Graphics.FONT_SMALL, status, Graphics.TEXT_JUSTIFY_CENTER);
        dc.drawText(dc.getWidth() / 2, dc.getHeight() / 2 - 28, Graphics.FONT_LARGE,
            speed == null ? "-- " + speedUnit : speed.toString() + " " + speedUnit, Graphics.TEXT_JUSTIFY_CENTER);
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
