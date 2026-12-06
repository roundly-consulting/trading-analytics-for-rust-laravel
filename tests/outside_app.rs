//! Outside a running application the helper returns an error instead of panicking.

use package_toolkit_for_rust_laravel::app::NoApplication;
use trading_analytics_for_rust_laravel::trading_analytics;

#[tokio::test]
async fn the_helper_errors_outside_an_application() {
    let Err(error) = trading_analytics().await else {
        panic!("trading_analytics() outside an application must fail");
    };
    assert!(error.downcast_ref::<NoApplication>().is_some());
}
